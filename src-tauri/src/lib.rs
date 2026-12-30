mod commands;

use commands::AuthState;
use std::sync::Mutex;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Ensure WebKit uses non-dma buffer renderer on Linux
    // This must be set before the webview is initialized.
    std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .manage(AuthState(Mutex::new(None)))
        .invoke_handler(tauri::generate_handler![
            commands::set_auth_token,
            commands::clear_auth_token,
            commands::get_auth_token,
            commands::exit_app,
            commands::get_current_user,
            commands::get_notifications,
            commands::delete_notification,
            commands::clear_all_notifications,
            commands::get_user,
            commands::get_public_profile,
            commands::get_mutual_friends,
            commands::get_group,
            commands::get_friends,
            commands::get_instance,
            commands::get_world,
            commands::search_worlds,
            commands::invite_myself_to_instance,
            commands::invite_user,
            commands::create_instance,
            commands::get_recent_instances,
            commands::get_favorite_groups,
            commands::get_favorites,
            commands::add_favorite,
            commands::remove_favorite,
            commands::get_my_avatars,
            commands::get_my_worlds,
            commands::get_file_analysis,
            commands::get_inventory,
            commands::send_boop,
            commands::resolve_asset_url,
        ])
        .setup(|app| {
            if let Some(token) = commands::load_persisted_auth_token(app.handle())? {
                let auth = app.state::<AuthState>();
                let mut current = auth
                    .0
                    .lock()
                    .map_err(|_| "failed to lock auth state")?;
                *current = Some(token);
            }

            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
