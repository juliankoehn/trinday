fn auto() -> bool {
    std::env::var_os("SPIKE_AUTO").is_some()
}

#[tauri::command]
fn auto_measure() -> bool {
    auto()
}

#[tauri::command]
fn report(app: tauri::AppHandle, result: String) {
    println!("{result}");
    if auto() {
        app.exit(0);
    }
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![auto_measure, report])
        .run(tauri::generate_context!())
        .expect("failed to start");
}
