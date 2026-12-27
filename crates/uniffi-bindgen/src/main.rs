//! UniFFI's own command. It has to be built here, so that it has the same version as the library.

fn main() {
    uniffi::uniffi_bindgen_main()
}
