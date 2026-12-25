use std::fs::{read_dir, read_to_string};
use std::net::IpAddr;

use crate::addresses::{is_company, is_public};

fn ip(text: &str) -> IpAddr {
    text.parse().expect(text)
}

#[test]
fn an_address_that_is_not_of_the_public_internet_is_known() {
    for text in "0.0.0.0 10.255.0.1 100.64.0.1 100.100.100.200 100.127.255.255 127.0.0.1 127.8.8.8 \
                 169.254.169.254 172.16.0.0 172.31.255.255 192.0.0.8 192.0.2.1 192.88.99.1 \
                 192.168.1.1 198.18.0.1 198.19.255.255 198.51.100.7 203.0.113.9 224.0.0.1 \
                 239.255.255.255 240.0.0.1 255.255.255.255 :: ::1 ::7f00:1 ::5db8:d822 fe80::1 \
                 fec0::1 fc00::1 fd00:ec2::254 fd20:ce::254 ff02::1 100::1 5f00::1 4000::1 \
                 2001::1 2001:1ff::1 2001:db8::1 3fff::1 3fff:fff:ffff::1 64:ff9b:1::5db8:d822 \
                 ::ffff:127.0.0.1 ::ffff:169.254.169.254 ::ffff:0:127.0.0.1 ::ffff:0:7f00:1 \
                 ::ffff:0:10.0.0.1 ::ffff:0:a00:1 ::ffff:0:a9fe:a9fe 64:ff9b::a00:1 2002:a00:1::"
        .split_whitespace()
    {
        assert!(!is_public(ip(text)), "{text}");
    }
    for text in "93.184.215.14 140.82.112.6 1.1.1.1 100.63.255.255 100.128.0.0 172.15.255.255 \
                 172.32.0.1 192.167.255.255 198.17.255.255 198.20.0.0 223.255.255.255 \
                 2606:4700::1111 2001:200::1 2001:4860:4860::8888 2a00:1450::1 \
                 ::ffff:140.82.112.6 ::ffff:0:140.82.112.6 64:ff9b::8c52:7006 2002:8c52:7006::"
        .split_whitespace()
    {
        assert!(is_public(ip(text)), "{text}");
    }
}

#[test]
fn only_the_companys_own_network_can_be_excepted() {
    for text in "10.0.0.1 172.16.0.1 192.168.1.1 fd12:3456::1 ::ffff:10.0.0.1".split(' ') {
        assert!(is_company(ip(text)), "{text}");
    }
    for text in "127.0.0.1 ::1 0.0.0.0 169.254.169.254 fe80::1 100.100.100.200 fd00:ec2::254 \
                 fd20:ce::254 fd00:c1::a9fe:a9fe fd00:42::42 fd00:a9fe:a9fe::1 224.0.0.1 ::ffff:127.0.0.1 ::ffff:169.254.169.254 93.184.215.14"
        .split_whitespace()
    {
        assert!(!is_company(ip(text)), "{text}");
    }
}

#[test]
fn the_addresses_of_the_old_proxy_are_judged_as_it_judged_them() {
    let traces = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../vectors/run-traces/egress-forward"
    );
    let mut seen = Vec::new();
    for entry in read_dir(traces).expect("the traces") {
        let trace = read_to_string(entry.expect("a trace").path()).expect("a trace");
        let asked = trace.split("refuses a name that resolves to ").nth(1);
        if let Some(address) = asked.and_then(|rest| rest.split('"').next()) {
            assert!(trace.contains("resolved_private"), "{address}");
            assert!(!is_public(ip(address)), "{address}");
            seen.push(address.to_owned());
        }
    }
    seen.sort();
    assert_eq!(
        seen.join(" "),
        "10.0.0.1 127.0.0.1 169.254.169.254 ::1 ::ffff:0:10.0.0.1 ::ffff:0:7f00:1 \
         ::ffff:10.0.0.1 fd00::1"
    );
    assert!(is_public(ip("93.184.215.14")));
}
