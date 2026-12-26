//! Converts a real page with the browser on this computer, if there is one.

use amrpdf_core::{html, text};
use std::io::Read;
use std::net::{TcpListener, UdpSocket};
use std::sync::{atomic::{AtomicUsize, Ordering}, Arc};

#[test]
fn converts_offline() {
    if html::find_browser().is_none() {
        eprintln!("no browser here, skipped");
        return;
    }
    // Stand-ins for the internet: nothing may ever reach them.
    let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
    let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
    let (t, u) = (tcp.local_addr().unwrap().port(), udp.local_addr().unwrap().port());
    let hits = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    std::thread::spawn(move || {
        for s in tcp.incoming().flatten() {
            h.fetch_add(1, Ordering::SeqCst);
            let _ = { s }.read(&mut [0; 64]);
        }
    });
    let h = hits.clone();
    std::thread::spawn(move || while udp.recv(&mut [0; 2048]).is_ok() { h.fetch_add(1, Ordering::SeqCst); });

    let dir = std::env::temp_dir().join(format!("amrpdf html tëst {}", std::process::id()));
    std::fs::create_dir_all(dir.join("css")).unwrap();
    std::fs::write(dir.join("css/style.css"), ".hidden{display:none} .next{break-before:page}").unwrap();
    let page = dir.join("my page #1.html");
    std::fs::write(
        &page,
        format!(
            r#"<!doctype html><title>Test</title><link rel=stylesheet href="css/style.css">
<h1>Café invoice</h1><p class=hidden>Unstyled</p><p id=js>waiting</p><a href="other%20page.html">Other</a>
<img src="http://127.0.0.1:{t}/a.png"><img src="http://localhost:{t}/b.png"><script src="//127.0.0.1:{t}/c.js"></script>
<h2 class=next>Second page</h2>
<script>
document.getElementById('js').textContent = 'Drawn by a script';
fetch('http://127.0.0.1:{t}/d').catch(()=>{{}});
try {{ navigator.sendBeacon('http://127.0.0.1:{t}/e') }} catch (e) {{}}
try {{ new WebSocket('ws://127.0.0.1:{t}/f') }} catch (e) {{}}
try {{ const p = new RTCPeerConnection({{iceServers:[{{urls:'stun:127.0.0.1:{u}'}}]}}); p.createDataChannel('x'); p.createOffer().then(o => p.setLocalDescription(o)) }} catch (e) {{}}
</script>"#
        ),
    )
    .unwrap();
    let out = html::to_pdf(&page);
    std::fs::remove_dir_all(&dir).unwrap();
    let out = out.unwrap();

    assert_eq!(hits.load(Ordering::SeqCst), 0, "the page reached the network");
    assert!(out.blocked >= 3, "only {} reported", out.blocked);
    let count = amrpdf_core::page_count(&out.pdf).unwrap();
    let pages = text::extract(&out.pdf, &(0..count).collect::<Vec<_>>()).unwrap();
    assert_eq!(pages.len(), 2, "{pages:?}");
    assert!(pages[0].contains("Café invoice") && pages[0].contains("Drawn by a script"), "{pages:?}");
    assert!(!pages[0].contains("Unstyled"), "the style sheet wasn't used");
    assert!(pages[1].contains("Second page"));
    let doc = lopdf::Document::load_mem(&out.pdf).unwrap();
    assert!(!format!("{:?}", doc.objects).contains("127.0.0.1"), "a link to the temporary server was left behind");
}
