//! "Protect a PDF": AES-256 encryption (PDF 2.0 security handler, R6) and
//! removing a known password.

use crate::{save, Error, Result};
use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
use lopdf::{Document, EncryptionState, EncryptionVersion, LoadOptions, Permissions};
use std::collections::BTreeMap;
use std::sync::Arc;

/// What a reader who only knows the *user* password may do.
#[derive(Debug, Clone, Copy)]
pub struct Allow {
    pub print: bool,
    pub copy: bool,
    pub modify: bool,
    pub annotate: bool,
    pub fill_forms: bool,
}

impl Default for Allow {
    fn default() -> Self {
        Allow { print: true, copy: true, modify: true, annotate: true, fill_forms: true }
    }
}

impl Allow {
    fn permissions(self) -> Permissions {
        let mut p = Permissions::empty();
        if self.print {
            p |= Permissions::PRINTABLE | Permissions::PRINTABLE_IN_HIGH_QUALITY;
        }
        if self.copy {
            p |= Permissions::COPYABLE | Permissions::COPYABLE_FOR_ACCESSIBILITY;
        }
        if self.modify {
            p |= Permissions::MODIFIABLE | Permissions::ASSEMBLABLE;
        }
        if self.annotate {
            p |= Permissions::ANNOTABLE;
        }
        if self.fill_forms {
            p |= Permissions::FILLABLE;
        }
        p | Permissions::COPYABLE_FOR_ACCESSIBILITY
    }
}

/// Is the file encrypted?
pub fn is_encrypted(bytes: &[u8]) -> bool {
    matches!(crate::load(bytes), Err(Error::PasswordRequired))
}

/// Open an encrypted document with its user or owner password.
pub fn open_with_password(bytes: &[u8], password: &str) -> Result<Document> {
    let doc = Document::load_mem_with_options(bytes, LoadOptions::with_password(password))
        .map_err(|_| Error::WrongPassword)?;
    if doc.is_encrypted() {
        return Err(Error::WrongPassword);
    }
    Ok(doc)
}

/// Remove encryption from a document, given its password.
pub fn unlock(bytes: &[u8], password: &str) -> Result<Vec<u8>> {
    let mut doc = open_with_password(bytes, password)?;
    save(&mut doc)
}

/// Encrypt with AES-256. `user_password` is needed to open the file (may be
/// empty to only restrict permissions); `owner_password` grants full access
/// (a random one is generated if `None`).
pub fn protect(bytes: &[u8], user_password: &str, owner_password: Option<&str>, allow: Allow) -> Result<Vec<u8>> {
    let mut doc = crate::load(bytes)?;
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|e| Error::Other(format!("random number generator failed: {e}")))?;
    let generated;
    let owner = match owner_password {
        Some(o) if !o.is_empty() => o,
        _ => {
            let mut r = [0u8; 16];
            getrandom::fill(&mut r).map_err(|e| Error::Other(e.to_string()))?;
            generated = r.iter().map(|b| format!("{b:02x}")).collect::<String>();
            &generated
        }
    };
    let filter: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
    let version = EncryptionVersion::V5 {
        encrypt_metadata: true,
        crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), filter)]),
        file_encryption_key: &key,
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: owner,
        user_password,
        permissions: allow.permissions(),
    };
    let state = EncryptionState::try_from(version)?;
    // Object streams cannot be used reliably together with encryption here,
    // so write a classic file.
    doc.encrypt(&state)?;
    let mut out = Vec::new();
    doc.save_to(&mut out)?;
    Ok(out)
}
