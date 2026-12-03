use rbitcoin_primitives::DisjointBits;

#[test]
fn place_above_adds_the_high_field() {
    assert_eq!(DisjointBits::place_above(0b0011, 0b0101, 4), 0b0101_0011);
}

#[test]
fn with_top_bit_keeps_a_nonzero_low_field() {
    assert_eq!(DisjointBits::with_top_bit(0), 1u64 << 63);
    assert_eq!(
        DisjointBits::with_top_bit((1u64 << 56) | 3),
        (1u64 << 63) | (1u64 << 56) | 3
    );
}
