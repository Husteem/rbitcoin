fn f() {
    let _: fn() -> bool = || ({ true } && false);
    let _: fn
    () -> bool = || ({ true } && false);
    let _: unsafe fn() -> bool = || ({ true } && false);
    let _: extern "C" fn() -> bool = || ({ true } && false);
}

fn keep(p: fn()) -> bool {
    let _ = p;
    true && false
}
