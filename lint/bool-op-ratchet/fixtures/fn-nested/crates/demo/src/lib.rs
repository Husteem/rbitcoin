pub fn outer() -> impl Fn() -> bool {
    fn inner(_: fn()) {}
    || true
}

pub fn split() -> impl Fn() -> bool {
    fn inner(_: fn
    ()) {}
    || true
}

pub fn uns() -> impl Fn() -> bool {
    fn inner(_: unsafe fn()) {}
    || true
}

pub fn ext() -> impl Fn() -> bool {
    fn inner(_: extern "C" fn()) {}
    || true
}

pub fn qual_split() -> impl Fn() -> bool {
    fn inner(_: unsafe
    fn()) {}
    || true
}

pub fn both() -> impl Fn() -> bool {
    fn inner(_: unsafe extern "C" fn()) {}
    || true
}

pub fn both_split() -> impl Fn() -> bool {
    fn inner(_: unsafe extern
    "C" fn()) {}
    || true
}
