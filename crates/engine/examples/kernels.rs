//! Print the kernel catalogue: `cargo run -p innards-engine --example kernels [group|kind]`.

fn main() {
    let want = std::env::args().nth(1);
    for k in innards_dsp::registry() {
        if want.as_deref().is_some_and(|w| w != k.group && w != k.kind) {
            continue;
        }
        println!("\n{} — {} [{}]\n  {}", k.kind, k.title, k.group, k.doc);
        for p in k.inputs {
            println!("  in  {p:?}");
        }
        println!("  out {}", k.outputs.join(", "));
        if !k.telemetry.is_empty() {
            println!("  telemetry: {}", k.telemetry);
        }
    }
}
