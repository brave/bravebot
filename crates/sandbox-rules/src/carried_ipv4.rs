//! The IPv4 address an IPv6 address carries, read from its bytes.
//!
//! A module of this crate, and included by path in `bravebot-core`, where a host a rule or a URL
//! names is put in the form it is compared in, since the kernel depends on no crate. The host list
//! and the public check in `bravebot-sandbox` call it here, so the rule is written once (CRED-5).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
verus! {
/// The first twelve bytes of an IPv4-mapped IPv6 address, `::ffff:0:0/96`.
pub open spec fn ipv4_mapped_prefix() -> Seq<u8> {
    seq![0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0xffu8, 0xffu8]
}

/// The first twelve bytes of an address in the NAT64 prefix `64:ff9b::/96`.
pub open spec fn nat64_prefix() -> Seq<u8> {
    seq![0u8, 0x64u8, 0xffu8, 0x9bu8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8]
}

/// An IPv6 address a connection reaches as the IPv4 address in its last four bytes: an
/// IPv4-mapped one, or one in the NAT64 prefix. Not the deprecated IPv4-compatible `::a.b.c.d`,
/// which would read `::1` as `0.0.0.1` (CRED-5).
pub open spec fn carries_ipv4(octets: Seq<u8>) -> bool {
    octets.len() == 16 && (octets.subrange(0, 12) == ipv4_mapped_prefix() || octets.subrange(0, 12)
        == nat64_prefix())
}

/// `::1`, the IPv6 loopback address, is not read as an IPv4 address.
pub proof fn loopback_carries_no_ipv4()
    ensures
        !carries_ipv4(seq![0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 1u8]),
{
    let loopback = seq![0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8, 1u8];
    assert(loopback.subrange(0, 12)[10] != ipv4_mapped_prefix()[10]);
    assert(loopback.subrange(0, 12)[1] != nat64_prefix()[1]);
}
}

/// The last four bytes of an IPv6 address, where its first twelve are `::ffff:0:0/96` or
/// `64:ff9b::/96`, and nothing for any other address.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r is Some <==> carries_ipv4(octets@),
        r is Some ==> r->Some_0@ == octets@.subrange(12, 16),
))]
pub fn carried_octets(octets: [u8; 16]) -> Option<[u8; 4]> {
    let mapped = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff];
    let nat64 = [0, 0x64, 0xff, 0x9b, 0, 0, 0, 0, 0, 0, 0, 0];
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(mapped@ =~= ipv4_mapped_prefix());
        assert(nat64@ =~= nat64_prefix());
    }
    if !starts_with(&octets, &mapped) && !starts_with(&octets, &nat64) {
        return None;
    }
    let carried = [octets[12], octets[13], octets[14], octets[15]];
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(carried@ =~= octets@.subrange(12, 16));
    }
    Some(carried)
}

/// Whether the first twelve bytes of an IPv6 address are `prefix`.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == (octets@.subrange(0, 12) == prefix@),
))]
fn starts_with(octets: &[u8; 16], prefix: &[u8; 12]) -> bool {
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= 12,
            forall|before: int| 0 <= before < at ==> octets@[before] == prefix@[before],
        decreases 12 - at,
    ))]
    while at < 12 {
        // A line of its own, so the mutation in verify/mutations.txt can rewrite it.
        let differs = octets[at] != prefix[at];
        if differs {
            return false;
        }
        at += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(octets@.subrange(0, 12) =~= prefix@);
    }
    true
}
