//! Actions and keys for checks, the Bin, click previews, cookie import, dictation and appearance
//! (contract.luau "Safety, import, dictation, appearance").
use crate::{agent_runner, appearance, approvals, bin_ui, cookies_import, dictation};
use serde_json::Value as Json;
use zgx_script::{ScriptHost, Value};

pub const ACTIONS: &[&str] = &[
    "set_check",
    "set_appearance",
    "set_shortcut_preset",
    "set_show_click_target",
    "bin_refresh",
    "bin_restore",
    "bin_empty",
    "import_cookies",
    "import_all",
    "dictation_start",
    "dictation_stop",
    "set_notifications",
    "forget_rule",
];

/// After agent_runner::install (publishing goes through its host).
pub fn install(host: &ScriptHost) {
    for name in ACTIONS {
        host.action(*name, move |arg| invoke(name, &arg));
    }
    publish_checks();
    appearance::publish();
    dictation::publish_idle();
    crate::notify::publish();
    agent_runner::set_shared("kite.import", Json::Null);
    bin_ui::start();
}

fn publish_checks() {
    agent_runner::set_shared("kite.checks", approvals::checks());
    agent_runner::set_shared("kite.remembered", approvals::remembered());
}

pub fn invoke(name: &str, arg: &Value) {
    let arg: Json = serde_json::from_str(&arg.to_json()).unwrap_or(Json::Null);
    match name {
        "set_check" => {
            if let (Some(c), Some(v)) = (arg["category"].as_str(), arg["check"].as_str()) {
                approvals::set_check(c, v);
                publish_checks();
            }
        }
        "set_appearance" => appearance::set_appearance(&arg),
        "set_shortcut_preset" => appearance::set_shortcut_preset(arg.as_str().unwrap_or("")),
        "set_show_click_target" => appearance::set_show_click_target(arg.as_bool().unwrap_or(false)),
        "bin_refresh" => bin_ui::publish(),
        "bin_restore" => {
            if let Some(id) = arg.as_str() {
                bin_ui::restore(id);
            }
        }
        "bin_empty" => bin_ui::empty(),
        "import_cookies" => {
            if let Some(from) = arg["from"].as_str() {
                cookies_import::import(from.to_string(), arg["profile"].as_str().unwrap_or(crate::profiles::DEFAULT).to_string());
            }
        }
        "import_all" => {
            if let Some(from) = arg["from"].as_str() {
                crate::importer::start(from.to_string(), arg["profile"].as_str().unwrap_or(crate::profiles::DEFAULT).to_string());
            }
        }
        "dictation_start" => dictation::start(arg["target"].as_str().unwrap_or("composer")),
        "dictation_stop" => dictation::stop(),
        "set_notifications" => crate::notify::set_enabled(arg.as_bool().unwrap_or(true)),
        "forget_rule" => {
            if let (Some(c), Some(s)) = (arg["category"].as_str(), arg["subject"].as_str()) {
                approvals::forget_rule(c, s);
                publish_checks();
            }
        }
        _ => eprintln!("kite: unknown action {name}"),
    }
}
