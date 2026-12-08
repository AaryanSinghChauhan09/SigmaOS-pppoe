use sigmaos_pppoe::*;

#[test]
fn crate_links_and_runs() {
    let pkt = [0x11, 0x09, 0, 0, 0, 0];
    assert!(parse_header(&pkt).is_some());
}
