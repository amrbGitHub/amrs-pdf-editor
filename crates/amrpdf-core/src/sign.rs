//! "Use a certificate": cryptographic digital signatures (PAdES baseline,
//! `ETSI.CAdES.detached`) and signature verification.
//!
//! * Sign with your own certificate from a `.p12` / `.pfx` file (RSA or
//!   ECDSA P-256), or create a self-signed certificate locally.
//! * Signatures are written as an *incremental update*: the original bytes
//!   are kept untouched, so earlier signatures stay valid and several people
//!   can sign one document in turn ("Request e-signatures", offline).
//! * [`verify`] checks that the signed bytes were not changed and that the
//!   signature matches the embedded certificate. It does not decide whether
//!   you *trust* that certificate: there is no built-in CA list.

use crate::der::{self, children, ctx, int, int_bytes, oid, read, seq, set, tlv};
use crate::geometry::{PageFrame, ViewRect};
use crate::util::{now_secs, page_annots, page_ids, pdf_date, pdf_string};
use crate::{load, Error, Result};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use p256::pkcs8::{DecodePrivateKey, DecodePublicKey, EncodePrivateKey, EncodePublicKey};
use sha2::{Digest, Sha256};

const OID_DATA: &str = "1.2.840.113549.1.7.1";
const OID_SIGNED_DATA: &str = "1.2.840.113549.1.7.2";
const OID_SHA256: &str = "2.16.840.1.101.3.4.2.1";
const OID_RSA: &str = "1.2.840.113549.1.1.1";
const OID_ECDSA_SHA256: &str = "1.2.840.10045.4.3.2";
const OID_CONTENT_TYPE: &str = "1.2.840.113549.1.9.3";
const OID_MESSAGE_DIGEST: &str = "1.2.840.113549.1.9.4";
const OID_SIGNING_TIME: &str = "1.2.840.113549.1.9.5";
const OID_SIGNING_CERT_V2: &str = "1.2.840.113549.1.9.16.2.47";
const OID_CN: &str = "2.5.4.3";
const OID_EMAIL: &str = "1.2.840.113549.1.9.1";

/// Space reserved for the signature (bytes). Enough for RSA-4096 chains.
const SIG_CAPACITY: usize = 16 * 1024;

enum Key {
    Rsa(Box<rsa::RsaPrivateKey>),
    P256(p256::ecdsa::SigningKey),
}

/// A private key plus its certificate chain (signing certificate first).
pub struct Signer {
    key: Key,
    chain: Vec<Vec<u8>>,
    /// Common name of the signing certificate.
    pub name: String,
}

/// Fields of an X.509 certificate we need.
struct CertInfo<'a> {
    serial: &'a [u8],
    issuer: &'a [u8],
    subject: &'a [u8],
    spki: &'a [u8],
}

fn parse_cert(der_bytes: &[u8]) -> Option<CertInfo<'_>> {
    let (cert, _) = read(der_bytes)?;
    let tbs = *children(cert.content).first()?;
    let f = children(tbs.content);
    let o = usize::from(f.first()?.tag == 0xa0);
    Some(CertInfo { serial: f.get(o)?.raw, issuer: f.get(o + 2)?.raw, subject: f.get(o + 4)?.raw, spki: f.get(o + 5)?.raw })
}

/// Common name (or e-mail) from a DER Name.
fn common_name(name: &[u8]) -> String {
    let Some((n, _)) = read(name) else { return String::new() };
    let mut email = String::new();
    for rdn in children(n.content) {
        for atv in children(rdn.content) {
            let parts = children(atv.content);
            if let [o, v] = parts.as_slice() {
                let id = der::oid_to_string(o.content);
                let val = String::from_utf8_lossy(v.content).into_owned();
                if id == OID_CN {
                    return val;
                }
                if id == OID_EMAIL {
                    email = val;
                }
            }
        }
    }
    email
}

fn random_bytes<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(|e| Error::Other(format!("random number generator failed: {e}")))?;
    Ok(b)
}

impl Signer {
    /// Load a `.p12` / `.pfx` file.
    pub fn from_pkcs12(data: &[u8], password: &str) -> Result<Signer> {
        let ks = p12_keystore::KeyStore::from_pkcs12(data, password, p12_keystore::Pkcs12ImportPolicy::Relaxed)
            .map_err(|e| Error::Other(format!("could not open certificate file (wrong password?): {e}")))?;
        let (_, chain) = ks.private_key_chain().ok_or_else(|| Error::Other("the certificate file contains no private key".into()))?;
        let pkcs8 = chain.key().as_der();
        let key = if let Ok(k) = rsa::RsaPrivateKey::from_pkcs8_der(pkcs8) {
            Key::Rsa(Box::new(k))
        } else if let Ok(k) = p256::ecdsa::SigningKey::from_pkcs8_der(pkcs8) {
            Key::P256(k)
        } else {
            return Err(Error::Other("unsupported key type: use RSA or ECDSA P-256".into()));
        };
        let public = match &key {
            Key::Rsa(k) => k.to_public_key().to_public_key_der().map(|d| d.as_bytes().to_vec()),
            Key::P256(k) => k.verifying_key().to_public_key_der().map(|d| d.as_bytes().to_vec()),
        }
        .map_err(|e| Error::Other(e.to_string()))?;
        let mut certs: Vec<Vec<u8>> = chain.certs().iter().map(|c| c.as_der().to_vec()).collect();
        // Put the certificate that matches the key first.
        if let Some(pos) = certs.iter().position(|c| parse_cert(c).map(|i| i.spki == public.as_slice()).unwrap_or(false)) {
            let leaf = certs.remove(pos);
            certs.insert(0, leaf);
        } else {
            return Err(Error::Other("no certificate in the file matches its private key".into()));
        }
        let name = parse_cert(&certs[0]).map(|c| common_name(c.subject)).unwrap_or_default();
        Ok(Signer { key, chain: certs, name })
    }

    /// Create a new self-signed ECDSA P-256 certificate, valid for `years`.
    /// Readers will show the signature as valid but the signer as unverified,
    /// because nobody vouches for a self-signed identity.
    pub fn self_signed(common: &str, email: Option<&str>, years: u32) -> Result<Signer> {
        let key = loop {
            if let Ok(k) = p256::ecdsa::SigningKey::from_slice(&random_bytes::<32>()?) {
                break k;
            }
        };
        let mut rdns = vec![set(&[seq(&[oid(OID_CN), tlv(der::UTF8, common.as_bytes())])])];
        if let Some(e) = email.filter(|e| !e.is_empty()) {
            rdns.push(set(&[seq(&[oid(OID_EMAIL), tlv(der::IA5, e.as_bytes())])]));
        }
        let name = tlv(der::SEQ, &rdns.concat());
        let mut serial = random_bytes::<16>()?;
        serial[0] &= 0x7f;
        let now = now_secs();
        let alg = seq(&[oid(OID_ECDSA_SHA256)]);
        let spki = key.verifying_key().to_public_key_der().map_err(|e| Error::Other(e.to_string()))?.as_bytes().to_vec();
        let key_usage = seq(&[oid("2.5.29.15"), tlv(0x01, &[0xff]), tlv(der::OCTETS, &tlv(der::BITS, &[6, 0xc0]))]);
        let basic = seq(&[oid("2.5.29.19"), tlv(der::OCTETS, &seq(&[]))]);
        let tbs = seq(&[
            ctx(0, &int(2)),
            int_bytes(&serial),
            alg.clone(),
            name.clone(),
            seq(&[der::utc_time(now - 60), der::utc_time(now + years.max(1) as i64 * 365 * 86_400)]),
            name,
            spki,
            ctx(3, &seq(&[key_usage, basic])),
        ]);
        let sig: p256::ecdsa::Signature = p256::ecdsa::signature::Signer::sign(&key, &tbs);
        let mut bits = vec![0u8];
        bits.extend_from_slice(sig.to_der().as_bytes());
        let cert = seq(&[tbs, alg, tlv(der::BITS, &bits)]);
        Ok(Signer { key: Key::P256(key), chain: vec![cert], name: common.to_string() })
    }

    /// Save key and certificate as a password-protected `.p12` file.
    pub fn to_pkcs12(&self, password: &str) -> Result<Vec<u8>> {
        let pkcs8 = match &self.key {
            Key::Rsa(k) => k.to_pkcs8_der().map(|d| d.as_bytes().to_vec()),
            Key::P256(k) => k.to_pkcs8_der().map(|d| d.as_bytes().to_vec()),
        }
        .map_err(|e| Error::Other(e.to_string()))?;
        let key = p12_keystore::PrivateKey::from_der(&pkcs8).map_err(|e| Error::Other(e.to_string()))?;
        let certs = self
            .chain
            .iter()
            .map(|c| p12_keystore::Certificate::from_der(c))
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| Error::Other(e.to_string()))?;
        let id = Sha256::digest(&self.chain[0])[..20].to_vec();
        let chain = p12_keystore::PrivateKeyChain::new(p12_keystore::LocalKeyId(id), key, certs);
        let mut ks = p12_keystore::KeyStore::new();
        ks.add_entry(&self.name, p12_keystore::KeyStoreEntry::PrivateKeyChain(chain));
        ks.writer(password).write().map_err(|e| Error::Other(e.to_string()))
    }

    /// The signing certificate (DER).
    pub fn certificate(&self) -> &[u8] {
        &self.chain[0]
    }

    fn sign_raw(&self, msg: &[u8]) -> (Vec<u8>, Vec<u8>) {
        match &self.key {
            Key::Rsa(k) => {
                use rsa::signature::{SignatureEncoding, Signer as _};
                let sk = rsa::pkcs1v15::SigningKey::<Sha256>::new((**k).clone());
                (seq(&[oid(OID_RSA), tlv(der::NULL, &[])]), sk.sign(msg).to_vec())
            }
            Key::P256(k) => {
                let sig: p256::ecdsa::Signature = p256::ecdsa::signature::Signer::sign(k, msg);
                (seq(&[oid(OID_ECDSA_SHA256)]), sig.to_der().as_bytes().to_vec())
            }
        }
    }

    /// Build a detached CMS SignedData over `digest` (SHA-256).
    fn cms(&self, digest: &[u8], time: i64) -> Result<Vec<u8>> {
        let leaf = parse_cert(&self.chain[0]).ok_or_else(|| Error::Other("invalid certificate".into()))?;
        let sha256 = seq(&[oid(OID_SHA256)]);
        let cert_hash = Sha256::digest(&self.chain[0]);
        let attrs = vec![
            seq(&[oid(OID_CONTENT_TYPE), set(&[oid(OID_DATA)])]),
            seq(&[oid(OID_SIGNING_TIME), set(&[der::utc_time(time)])]),
            seq(&[oid(OID_MESSAGE_DIGEST), set(&[tlv(der::OCTETS, digest)])]),
            seq(&[oid(OID_SIGNING_CERT_V2), set(&[seq(&[seq(&[seq(&[tlv(der::OCTETS, &cert_hash)])])])])]),
        ];
        let signed_attrs = set(&attrs);
        let (sig_alg, signature) = self.sign_raw(&signed_attrs);
        let (attrs_tlv, _) = read(&signed_attrs).unwrap();
        let signer_info = seq(&[
            int(1),
            seq(&[leaf.issuer.to_vec(), leaf.serial.to_vec()]),
            sha256.clone(),
            tlv(0xa0, attrs_tlv.content),
            sig_alg,
            tlv(der::OCTETS, &signature),
        ]);
        let signed_data = seq(&[int(1), set(&[sha256]), seq(&[oid(OID_DATA)]), ctx(0, &self.chain.concat()), set(&[signer_info])]);
        Ok(seq(&[oid(OID_SIGNED_DATA), ctx(0, &signed_data)]))
    }
}

/// How to sign.
#[derive(Debug, Clone, Default)]
pub struct SignOptions {
    pub reason: String,
    pub location: String,
    pub contact: String,
    /// Page for a new visible signature (0-based).
    pub page: usize,
    /// Visible signature box (view space). `None` = invisible signature.
    pub rect: Option<ViewRect>,
    /// Sign an existing empty signature field with this name instead.
    pub field: Option<String>,
}

fn find_startxref(bytes: &[u8]) -> Option<usize> {
    let tail_start = bytes.len().saturating_sub(2048);
    let tail = &bytes[tail_start..];
    let pos = tail.windows(9).rposition(|w| w == b"startxref")?;
    let rest = std::str::from_utf8(&tail[pos + 9..]).ok()?;
    rest.split_whitespace().next()?.parse().ok()
}

fn serialize(obj: &Object) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    lopdf::Writer::write_object(&mut out, obj)?;
    Ok(out)
}

/// Empty signature fields (name, page) that are waiting to be signed.
pub fn unsigned_fields(bytes: &[u8]) -> Result<Vec<(String, usize)>> {
    let doc = load(bytes)?;
    let mut out = Vec::new();
    for (i, page) in page_ids(&doc).into_iter().enumerate() {
        for a in page_annots(&doc, page) {
            let Some(d) = crate::util::deref_dict(&doc, &a) else { continue };
            let parent = d.get(b"Parent").ok().and_then(|p| crate::util::deref_dict(&doc, p));
            let field = if d.has(b"FT") { Some(&d) } else { parent.as_ref() };
            if let Some(f) = field {
                if f.get(b"FT").and_then(Object::as_name).ok() == Some(b"Sig") && !f.has(b"V") {
                    let name = f.get(b"T").ok().and_then(|t| lopdf::decode_text_string(t).ok()).unwrap_or_default();
                    out.push((name, i));
                }
            }
        }
    }
    Ok(out)
}

/// Digitally sign a document. Returns the signed file.
pub fn sign(bytes: &[u8], signer: &Signer, opts: &SignOptions) -> Result<Vec<u8>> {
    let doc = load(bytes)?;
    let prev = find_startxref(bytes).ok_or_else(|| Error::Other("could not find the cross-reference table".into()))?;
    let classic = bytes.get(prev..prev + 4) == Some(b"xref");
    let ids = page_ids(&doc);
    let size = doc.trailer.get(b"Size").and_then(Object::as_i64).unwrap_or(0).max(doc.max_id as i64 + 1) as u32;
    let mut next = size;
    let mut new_id = || {
        let id = (next, 0u16);
        next += 1;
        id
    };
    let time = now_secs();
    let mut objects: Vec<(ObjectId, Vec<u8>)> = Vec::new();

    // Locate or create the signature field.
    let existing_field = match &opts.field {
        Some(name) => {
            let mut found = None;
            for (i, page) in ids.iter().enumerate() {
                for a in page_annots(&doc, *page) {
                    if let Ok(r) = a.as_reference() {
                        let d = doc.get_dictionary(r)?;
                        let t = d.get(b"T").ok().and_then(|t| lopdf::decode_text_string(t).ok());
                        if t.as_deref() == Some(name) && d.get(b"FT").and_then(Object::as_name).ok() == Some(b"Sig") {
                            found = Some((r, i));
                        }
                    }
                }
            }
            Some(found.ok_or_else(|| Error::Other(format!("no signature field named '{name}'")))?)
        }
        None => None,
    };
    let page_index = existing_field.map(|(_, p)| p).unwrap_or(opts.page);
    let page_id = *ids.get(page_index).ok_or(Error::PageOutOfRange(page_index + 1, ids.len()))?;
    let frame = PageFrame::of(&doc, page_id);

    let sig_id = new_id();
    let field_id = existing_field.map(|(r, _)| r).unwrap_or_else(&mut new_id);
    let mut field: Dictionary = match existing_field {
        Some((r, _)) => doc.get_dictionary(r)?.clone(),
        None => {
            let n = crate::forms::list(bytes).map(|f| f.len()).unwrap_or(0) + 1;
            let rect = opts.rect.map(|r| frame.rect_to_user(r)).unwrap_or([0.0; 4]);
            dictionary! {
                "Type" => "Annot", "Subtype" => "Widget", "FT" => "Sig",
                "T" => lopdf::text_string(&format!("Signature{n}")),
                "Rect" => rect.iter().map(|v| Object::Real((*v).into())).collect::<Vec<_>>(),
                "F" => 132, "P" => page_id,
            }
        }
    };
    field.set("V", sig_id);
    // Visible appearance.
    let rect: Vec<f32> = field.get(b"Rect").and_then(Object::as_array).map(|a| a.iter().filter_map(|o| o.as_float().ok()).collect()).unwrap_or_default();
    if rect.len() == 4 && (rect[2] - rect[0]).abs() > 1.0 && (rect[3] - rect[1]).abs() > 1.0 {
        let (w, h) = ((rect[2] - rect[0]).abs(), (rect[3] - rect[1]).abs());
        let (y, m, d, hh, mm, _) = crate::util::civil(time);
        let mut lines = vec![format!("Digitally signed by {}", signer.name), format!("Date: {y:04}-{m:02}-{d:02} {hh:02}:{mm:02} UTC")];
        if !opts.reason.is_empty() {
            lines.push(format!("Reason: {}", opts.reason));
        }
        if !opts.location.is_empty() {
            lines.push(format!("Location: {}", opts.location));
        }
        let size = (h / (lines.len() as f32 * 1.3)).min(10.0).max(4.0);
        let mut ops = format!("0.92 0.95 1 rg 0 0 {w} {h} re f 0.2 0.35 0.7 RG 1 w 0.5 0.5 {} {} re S BT /F1 {size} Tf 0.1 0.15 0.35 rg {} TL 4 {} Td ", w - 1.0, h - 1.0, size * 1.25, h - size - 3.0);
        for l in &lines {
            ops.push_str(&format!("{} Tj T* ", pdf_string(l)));
        }
        ops.push_str("ET");
        let ap_id = new_id();
        let ap = Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), w.into(), h.into()],
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => crate::util::standard_font("Helvetica") } } },
            ops.into_bytes(),
        );
        objects.push((ap_id, serialize(&Object::Stream(ap))?));
        field.set("AP", dictionary! { "N" => ap_id });
    }
    field.set("F", 132);
    objects.push((field_id, serialize(&Object::Dictionary(field))?));

    if existing_field.is_none() {
        let mut page = doc.get_dictionary(page_id)?.clone();
        let mut annots = page_annots(&doc, page_id);
        annots.push(Object::Reference(field_id));
        page.set("Annots", annots);
        objects.push((page_id, serialize(&Object::Dictionary(page))?));
    }
    // AcroForm with the field listed and SigFlags = SignaturesExist | AppendOnly.
    let root_id = doc.trailer.get(b"Root").and_then(Object::as_reference)?;
    let form_entry = doc.catalog()?.get(b"AcroForm").ok().cloned();
    let (form_id, mut form) = match &form_entry {
        Some(Object::Reference(r)) => (*r, doc.get_dictionary(*r)?.clone()),
        Some(Object::Dictionary(d)) => (new_id(), d.clone()),
        _ => (new_id(), Dictionary::new()),
    };
    let mut fields = form.get(b"Fields").ok().and_then(|f| doc.dereference(f).ok()).and_then(|(_, f)| f.as_array().ok().cloned()).unwrap_or_default();
    if !fields.iter().any(|f| f.as_reference().ok() == Some(field_id)) && existing_field.is_none() {
        fields.push(Object::Reference(field_id));
    }
    form.set("Fields", fields);
    form.set("SigFlags", 3);
    objects.push((form_id, serialize(&Object::Dictionary(form))?));
    if !matches!(form_entry, Some(Object::Reference(_))) {
        let mut cat = doc.catalog()?.clone();
        cat.set("AcroForm", form_id);
        objects.push((root_id, serialize(&Object::Dictionary(cat))?));
    }

    // The signature dictionary, with placeholders patched below.
    let br_placeholder = "[0 9999999999 9999999999 9999999999]";
    let mut sig = format!(
        "<< /Type /Sig /Filter /Adobe.PPKLite /SubFilter /ETSI.CAdES.detached /ByteRange {br_placeholder} /Contents <{}> /M {}",
        "0".repeat(SIG_CAPACITY * 2),
        pdf_string(&pdf_date(time))
    );
    sig.push_str(&format!(" /Name {}", pdf_string(&signer.name)));
    for (k, v) in [("Reason", &opts.reason), ("Location", &opts.location), ("ContactInfo", &opts.contact)] {
        if !v.is_empty() {
            sig.push_str(&format!(" /{k} {}", pdf_string(v)));
        }
    }
    sig.push_str(" >>");
    objects.push((sig_id, sig.into_bytes()));

    // Write the incremental update.
    let mut out = bytes.to_vec();
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }
    let mut offsets: Vec<(u32, usize)> = Vec::new();
    for (id, body) in &objects {
        offsets.push((id.0, out.len()));
        out.extend_from_slice(format!("{} 0 obj\n", id.0).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let mut trailer_extra = String::new();
    for key in [b"Info".as_slice(), b"ID".as_slice()] {
        if let Ok(v) = doc.trailer.get(key) {
            trailer_extra.push_str(&format!(" /{} {}", String::from_utf8_lossy(key), String::from_utf8_lossy(&serialize(v)?)));
        }
    }
    offsets.sort();
    if classic {
        let xref_pos = out.len();
        let mut x = String::from("xref\n");
        for (id, off) in &offsets {
            x.push_str(&format!("{id} 1\n{off:010} 00000 n \n"));
        }
        x.push_str(&format!("trailer\n<< /Size {next} /Root {} 0 R /Prev {prev}{trailer_extra} >>\nstartxref\n{xref_pos}\n%%EOF\n", root_id.0));
        out.extend_from_slice(x.as_bytes());
    } else {
        let xref_id = next;
        let xref_pos = out.len();
        offsets.push((xref_id, xref_pos));
        let mut data = Vec::new();
        let mut index = String::new();
        for (id, off) in &offsets {
            index.push_str(&format!("{id} 1 "));
            data.push(1u8);
            data.extend_from_slice(&(*off as u32).to_be_bytes());
            data.extend_from_slice(&[0, 0]);
        }
        out.extend_from_slice(
            format!(
                "{xref_id} 0 obj\n<< /Type /XRef /Size {} /Index [{}] /W [1 4 2] /Root {} 0 R /Prev {prev}{trailer_extra} /Length {} >>\nstream\n",
                xref_id + 1,
                index.trim_end(),
                root_id.0,
                data.len()
            )
            .as_bytes(),
        );
        out.extend_from_slice(&data);
        out.extend_from_slice(format!("\nendstream\nendobj\nstartxref\n{xref_pos}\n%%EOF\n").as_bytes());
    }

    // Patch the byte range and signature.
    let search_from = bytes.len();
    let find = |needle: &[u8], buf: &[u8]| buf[search_from..].windows(needle.len()).position(|w| w == needle).map(|p| p + search_from);
    let br_pos = find(br_placeholder.as_bytes(), &out).ok_or_else(|| Error::Other("internal: byte range not found".into()))?;
    let contents_pos = find(b"/Contents <", &out).ok_or_else(|| Error::Other("internal: contents not found".into()))? + b"/Contents ".len();
    let a = contents_pos;
    let b = a + SIG_CAPACITY * 2 + 2;
    let c = out.len() - b;
    let mut br = format!("[0 {a} {b} {c}");
    br.push_str(&" ".repeat(br_placeholder.len() - br.len() - 1));
    br.push(']');
    out[br_pos..br_pos + br_placeholder.len()].copy_from_slice(br.as_bytes());
    let mut hasher = Sha256::new();
    hasher.update(&out[..a]);
    hasher.update(&out[b..]);
    let cms = signer.cms(&hasher.finalize(), time)?;
    if cms.len() > SIG_CAPACITY {
        return Err(Error::Other("certificate chain too large for the reserved signature space".into()));
    }
    let hex: String = cms.iter().map(|x| format!("{x:02x}")).collect();
    out[a + 1..a + 1 + hex.len()].copy_from_slice(hex.as_bytes());
    Ok(out)
}

/// The result of checking one signature.
#[derive(Debug, Clone)]
pub struct SignatureInfo {
    pub field: String,
    pub signer: String,
    pub signed_at: String,
    pub reason: String,
    /// The signed bytes are unchanged and the signature matches the
    /// certificate inside it.
    pub valid: bool,
    /// Content was added after this signature (e.g. later signatures or
    /// edits). The signed revision itself may still be intact.
    pub modified_after: bool,
    pub self_signed: bool,
    pub problem: Option<String>,
}

/// Check every signature in the document.
pub fn verify(bytes: &[u8]) -> Result<Vec<SignatureInfo>> {
    let doc: Document = load(bytes)?;
    let mut names = std::collections::HashMap::new();
    for obj in doc.objects.values() {
        if let Ok(d) = obj.as_dict() {
            if let (Ok(v), Ok(t)) = (d.get(b"V").and_then(Object::as_reference), d.get(b"T")) {
                names.insert(v, lopdf::decode_text_string(t).unwrap_or_default());
            }
        }
    }
    let mut out = Vec::new();
    for (id, obj) in &doc.objects {
        let Ok(d) = obj.as_dict() else { continue };
        if !(d.has(b"ByteRange") && d.has(b"Contents")) {
            continue;
        }
        let text = |k: &[u8]| d.get(k).ok().and_then(|o| lopdf::decode_text_string(o).ok()).unwrap_or_default();
        let mut info = SignatureInfo {
            field: names.get(id).cloned().unwrap_or_default(),
            signer: text(b"Name"),
            signed_at: text(b"M"),
            reason: text(b"Reason"),
            valid: false,
            modified_after: false,
            self_signed: false,
            problem: None,
        };
        match check(bytes, d) {
            Ok((signer, self_signed, whole)) => {
                if !signer.is_empty() {
                    info.signer = signer;
                }
                info.valid = true;
                info.self_signed = self_signed;
                info.modified_after = !whole;
            }
            Err(e) => info.problem = Some(e),
        }
        out.push(info);
    }
    Ok(out)
}

/// Returns (signer name, self-signed?, covers the whole file?).
fn check(file: &[u8], sig: &Dictionary) -> std::result::Result<(String, bool, bool), String> {
    let br: Vec<usize> = sig
        .get(b"ByteRange")
        .and_then(Object::as_array)
        .map_err(|_| "missing byte range")?
        .iter()
        .filter_map(|o| o.as_i64().ok().map(|v| v as usize))
        .collect();
    if br.len() != 4 || br[0] != 0 || br[1] > br[2] || br[2] + br[3] > file.len() {
        return Err("malformed byte range".into());
    }
    let contents = sig.get(b"Contents").and_then(Object::as_str).map_err(|_| "missing signature contents")?;
    let (ci, _) = read(contents).ok_or("signature is not valid DER")?;
    let ci_parts = children(ci.content);
    let sd = ci_parts.get(1).and_then(|w| children(w.content).first().copied()).ok_or("not a CMS SignedData")?;
    let sd_parts = children(sd.content);
    let certs: Vec<&[u8]> = sd_parts.iter().find(|t| t.tag == 0xa0).map(|t| children(t.content).iter().map(|c| c.raw).collect()).unwrap_or_default();
    let signer_infos = sd_parts.iter().rev().find(|t| t.tag == der::SET).ok_or("no signer info")?;
    let si = *children(signer_infos.content).first().ok_or("no signer info")?;
    let si_parts = children(si.content);
    let sid = si_parts.get(1).ok_or("no signer id")?;
    let digest_alg = si_parts.get(2).and_then(|a| children(a.content).first().map(|o| der::oid_to_string(o.content))).unwrap_or_default();
    if digest_alg != OID_SHA256 {
        return Err(format!("unsupported digest algorithm {digest_alg}"));
    }
    let attrs = si_parts.iter().find(|t| t.tag == 0xa0).ok_or("no signed attributes")?;
    let signature = si_parts.last().ok_or("no signature")?.content;
    let mut message_digest = None;
    for a in children(attrs.content) {
        let p = children(a.content);
        if p.len() == 2 && der::oid_to_string(p[0].content) == OID_MESSAGE_DIGEST {
            message_digest = children(p[1].content).first().map(|v| v.content.to_vec());
        }
    }
    let mut h = Sha256::new();
    h.update(&file[br[0]..br[1]]);
    h.update(&file[br[2]..br[2] + br[3]]);
    if message_digest.as_deref() != Some(&h.finalize()[..]) {
        return Err("the document was changed after it was signed".into());
    }
    // Find the signer's certificate (issuer + serial).
    let sid_parts = children(sid.content);
    let cert = certs
        .iter()
        .find(|c| parse_cert(c).map(|i| sid_parts.len() == 2 && i.issuer == sid_parts[0].raw && i.serial == sid_parts[1].raw).unwrap_or(false))
        .or(certs.first())
        .ok_or("no certificate in signature")?;
    let ci = parse_cert(cert).ok_or("invalid certificate")?;
    let signed = tlv(der::SET, attrs.content);
    let ok = if let Ok(k) = rsa::RsaPublicKey::from_public_key_der(ci.spki) {
        use rsa::signature::Verifier;
        let vk = rsa::pkcs1v15::VerifyingKey::<Sha256>::new(k);
        rsa::pkcs1v15::Signature::try_from(signature).map(|s| vk.verify(&signed, &s).is_ok()).unwrap_or(false)
    } else if let Ok(k) = p256::ecdsa::VerifyingKey::from_public_key_der(ci.spki) {
        use p256::ecdsa::signature::Verifier;
        p256::ecdsa::Signature::from_der(signature).map(|s| k.verify(&signed, &s).is_ok()).unwrap_or(false)
    } else {
        return Err("unsupported key type".into());
    };
    if !ok {
        return Err("signature does not match the certificate".into());
    }
    Ok((common_name(ci.subject), ci.subject == ci.issuer, br[2] + br[3] == file.len()))
}
