// A new migration alone does not make cargo build again, and tests would run without it.
fn main() {
    println!("cargo::rerun-if-changed=migrations");
}
