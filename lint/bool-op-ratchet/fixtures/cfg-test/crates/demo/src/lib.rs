fn prod(a: bool, b: bool) -> bool {
    a || b
}

const PLAIN: bool = true && false;

#[cfg(test)]
const TEST_OK: bool = true && false;

#[cfg(test)]
const SPLIT: bool = true &&
    false;

#[cfg(test)]
static TEST_STATIC: bool = true && false;

#[cfg(test)]
type TestAlias = [bool; 1];

#[cfg(all(test))]
const ALL_TEST: bool = true && false;

#[cfg(all(test, feature = "x"))]
const ALL_MORE: bool = true && false;

#[cfg(any(test))]
const ANY_ONLY: bool = true && false;

#[cfg(any(test, feature = "x"))]
const ANY_WIDE: bool = true && false;

#[cfg(not(test))]
const NOT_TEST: bool = true && false;

#[cfg(all(any(test)))]
const NEST: bool = true && false;

#[cfg(not(not(test)))]
const NOT_NOT: bool = true && false;

#[cfg(feature = "test")]
const FEAT: bool = true && false;

#[cfg(all(
    any(test)
))]
const NEST_SPLIT: bool = true && false;

#[cfg(
    test
)]
const SPLIT_ATTR: bool = true && false;

#[cfg(
    not(test)
)]
const SPLIT_NOT: bool = true && false;

fn after(a: bool, b: bool) -> bool {
    a && b
}
