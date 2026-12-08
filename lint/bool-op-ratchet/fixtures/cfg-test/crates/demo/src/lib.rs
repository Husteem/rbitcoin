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

#[cfg(unix)]
#[cfg(test)]
fn unix_then_test(a: bool, b: bool) -> bool {
    a && b
}

#[cfg(test)]
#[cfg(unix)]
const TEST_THEN_UNIX: bool = true && false;

#[cfg(test)]
#[allow(dead_code)]
fn allowed(a: bool, b: bool) -> bool {
    a && b
}

#[cfg(any(test, unix))]
fn wide(a: bool, b: bool) -> bool {
    a && b
}

#[cfg(not(test))]
#[cfg(unix)]
fn not_test_and_unix(a: bool, b: bool) -> bool {
    a && b
}

#[cfg(
    test
)]
const HIDDEN_NEXT: bool = true && false;

#[cfg(
    test
)] const HIDDEN_SAME: bool = true && false;

fn after(a: bool, b: bool) -> bool {
    a && b
}

// Each attribute binds to the next item. A test item on the same line
// does not hide a production item before or after it.
#[cfg(unix)] fn prod_then_helper(a: bool, b: bool) -> bool { a && b } #[cfg(test)] fn helper_after_prod() { a && b }

#[cfg(test)] fn helper_then_prod() { true && false } fn prod_after_helper(a: bool, b: bool) -> bool { a && b }

#[cfg(unix)] #[cfg(test)] fn both_attrs() { true && false } fn prod_after_both(a: bool, b: bool) -> bool { a || b }

#[cfg(unix)] #[cfg(test)] fn same_line_attrs(a: bool, b: bool) -> bool { a && b }

#[cfg(test)] const HIDDEN_CONST: bool = true && false; fn prod_after_const(a: bool, b: bool) -> bool { a && b }

#[cfg(test)] fn helper_empty() {} #[cfg(unix)] fn prod_after_empty(a: bool, b: bool) -> bool { a && b }

#[cfg(test)] const BLOCK_AND: bool = { true } && false;

#[cfg(test)] const BLOCK_ONLY: bool = { true && false };

#[cfg(test)]
const SPLIT_BLOCK: bool = {
    true && false
};

#[cfg(test)]
const fn test_const_fn(a: bool, b: bool) -> bool {
    a && b
}

fn after_const_fn(a: bool, b: bool) -> bool {
    a && b
}

#[cfg(test)] const fn hidden_const_fn() -> bool { true && false } fn prod_after_const_fn(a: bool, b: bool) -> bool { a && b }

fn prod_split_body(a: bool, b: bool) -> bool
{
    a && b
}
