use slint::ComponentHandle;

use crate::controllers::{auth_controller, enroll_controller};
use crate::{AppState, AuthState, MainWindow};

use super::{Ui, format, load_all};

pub fn bind(ui: &Ui, window: &MainWindow) {
    let state = window.global::<AuthState>();
    {
        let ui = ui.clone();
        state.on_login(move |username, password| login(&ui, username.into(), password.into()));
    }
    {
        let ui = ui.clone();
        state.on_logout(move || logout(&ui));
    }
}

fn login(ui: &Ui, username: String, password: String) {
    let task_ui = ui.clone();
    let apply_ui = ui.clone();
    ui.spawn(
        async move {
            let user = auth_controller::login(&task_ui.ctx, &username, &password).await;
            if let Ok(user) = &user {
                task_ui.session().user_id = Some(user.user_id);
            }
            user
        },
        move |window, result| {
            let state = window.global::<AuthState>();
            match result {
                Ok(user) => {
                    state.set_initial(format::initials(&user.username).into());
                    state.set_username(user.username.into());
                    state.set_error("".into());
                    window.global::<AppState>().set_page(0);
                    state.set_logged_in(true);
                    load_all(&apply_ui);
                }
                Err(error) => state.set_error(error.to_string().into()),
            }
        },
    );
}

fn logout(ui: &Ui) {
    ui.session().user_id = None;
    let _ = enroll_controller::cancel(&ui.ctx);
    ui.update(|window| {
        let state = window.global::<AuthState>();
        state.set_error("".into());
        state.set_logged_in(false);
    });
}
