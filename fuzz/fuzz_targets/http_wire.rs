#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| rbitcoin_fuzz::http_wire::run_input(data));
