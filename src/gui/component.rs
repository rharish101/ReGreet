// SPDX-FileCopyrightText: 2022 The ReGreet Authors
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! Setup for using the greeter as a Relm4 component

use std::path::PathBuf;

use relm4::{
    AsyncComponentSender,
    component::{AsyncComponent, AsyncComponentParts},
    gtk::{gdk::Paintable, glib::GString, prelude::*},
    prelude::*,
};
use tracing::{debug, info, warn};

use crate::config::BgFit;

use super::messages::{CommandMsg, InputMsg, UserSessInfo};
use super::model::{Greeter, InputMode, Updates};
use super::templates::Ui;

/// Load GTK settings from the greeter config.
fn setup_settings(model: &Greeter, root: &gtk::ApplicationWindow) {
    let settings = root.settings();
    let config = if let Some(config) = model.config.get_gtk_settings() {
        config
    } else {
        return;
    };

    debug!(
        "Setting dark theme: {}",
        config.application_prefer_dark_theme
    );
    settings.set_gtk_application_prefer_dark_theme(config.application_prefer_dark_theme);

    if let Some(cursor_theme) = &config.cursor_theme_name {
        debug!("Setting cursor theme: {cursor_theme}");
        settings.set_gtk_cursor_theme_name(config.cursor_theme_name.as_deref());
    };

    debug!("Setting cursor blink: {}", config.cursor_blink);
    settings.set_gtk_cursor_blink(config.cursor_blink);

    if let Some(font) = &config.font_name {
        debug!("Setting font: {font}");
        settings.set_gtk_font_name(config.font_name.as_deref());
    };

    if let Some(icon_theme) = &config.icon_theme_name {
        debug!("Setting icon theme: {icon_theme}");
        settings.set_gtk_icon_theme_name(config.icon_theme_name.as_deref());
    };

    if let Some(theme) = &config.theme_name {
        debug!("Setting theme: {theme}");
        settings.set_gtk_theme_name(config.theme_name.as_deref());
    };
}

/// Populate the user and session combo boxes with entries.
fn setup_users_sessions(model: &Greeter, widgets: &GreeterWidgets) {
    // The user that is shown during initial login
    let mut initial_username = None;
    // The session that is shown during initial login, used when there is no last-used session for
    // the chosen user.
    let mut initial_session = None;

    // Populate the usernames combo box.
    for (user, username) in model.sys_util.get_users().iter() {
        debug!("Found user: {user}");
        if initial_username.is_none() {
            initial_username = Some(username.clone());
        }
        widgets.ui.usernames_box.append(Some(username), user);
    }

    // Populate the sessions combo box.
    for session in model.sys_util.get_sessions().keys() {
        debug!("Found session: {session}");
        if initial_session.is_none() {
            initial_session = Some(session.clone());
        }
        widgets.ui.sessions_box.append(Some(session), session);
    }

    // If the last user is known, show their login initially.
    if let Some(last_user) = model.cache.get_last_user() {
        initial_username = Some(last_user.to_string());
    } else if let Some(user) = &initial_username {
        info!("Using first found user '{user}' as initial user");
    }

    // Set the user shown initially at login.
    if !widgets
        .ui
        .usernames_box
        .set_active_id(initial_username.as_deref())
    {
        if let Some(user) = &initial_username {
            warn!("Couldn't find user '{user}' to set as the initial user");
        }
    }

    // If there's no last-used session for the initial user, then the sessions box won't have
    // anything chosen, and thus remain empty. So detect this case (which should be
    // mutually-exclusive) with setting the initial user as above.
    if let Some(user) = &initial_username {
        if !model.cache.has_last_session(user)
            && initial_session.is_some()
            && !widgets
                .ui
                .sessions_box
                .set_active_id(initial_session.as_deref())
        {
            if let Some(sess) = &initial_session {
                warn!("Couldn't find session '{sess}' to set as the initial session");
            }
        }
    }
}

/// Show the given background, crossfading from the current one if `animate` is true.
///
/// The background stack holds two pictures; the new background is put in the hidden one, which
/// is then made visible.
fn apply_background(widgets: &GreeterWidgets, paintable: Option<&Paintable>, animate: bool) {
    let stack = &widgets.ui.background;
    let (visible, hidden) = if stack.visible_child().as_ref()
        == Some(widgets.ui.background_a.upcast_ref::<gtk::Widget>())
    {
        (&widgets.ui.background_a, &widgets.ui.background_b)
    } else {
        (&widgets.ui.background_b, &widgets.ui.background_a)
    };

    if !animate {
        visible.set_paintable(paintable);
        hidden.set_paintable(None::<&Paintable>);
        return;
    }

    hidden.set_paintable(paintable);
    stack.set_visible_child(hidden);
}

/// The info required to initialize the greeter
pub struct GreeterInit {
    pub config_path: PathBuf,
    pub css_path: PathBuf,
    pub demo: bool,
}

#[relm4::component(pub, async)]
impl AsyncComponent for Greeter {
    type Input = InputMsg;
    type Output = ();
    type Init = GreeterInit;
    type CommandOutput = CommandMsg;

    view! {
        // The `view!` macro needs a proper widget, not a template, as the root.
        #[name = "window"]
        gtk::ApplicationWindow {
            // Name the UI widget, otherwise the inner children cannot be accessed by name.
            #[name = "ui"]
            #[template]
            Ui {
                #[template_child]
                background,

                #[template_child]
                clock_frame {
                    model.clock.widget(),
                },

                #[template_child]
                message_label {
                    set_label: model.config.get_default_message(),
                },
                #[template_child]
                session_label {
                    #[track(model.updates.changed(Updates::input_mode()))]
                    set_visible: !model.updates.is_input(),
                },
                #[template_child]
                usernames_box {
                    #[track(
                        model.updates.changed(Updates::manual_user_mode())
                        || model.updates.changed(Updates::input_mode())
                    )]
                    set_sensitive: !model.updates.manual_user_mode && !model.updates.is_input(),
                    #[track(model.updates.changed(Updates::manual_user_mode()))]
                    set_visible: !model.updates.manual_user_mode,
                    connect_changed[
                        sender,
                        username_entry = ui.username_entry.clone(),
                        sessions_box = ui.sessions_box.clone(),
                        session_entry = ui.session_entry.clone(),
                    ] => move |this| sender.input(
                        Self::Input::UserChanged(
                            UserSessInfo::extract(this, &username_entry, &sessions_box, &session_entry)
                        )
                    ),
                },
                #[template_child]
                username_entry {
                    #[track(
                        model.updates.changed(Updates::manual_user_mode())
                        || model.updates.changed(Updates::input_mode())
                    )]
                    set_sensitive: model.updates.manual_user_mode && !model.updates.is_input(),
                    #[track(model.updates.changed(Updates::manual_user_mode()))]
                    set_visible: model.updates.manual_user_mode,
                },
                #[template_child]
                sessions_box {
                    #[track(
                        model.updates.changed(Updates::manual_sess_mode())
                        || model.updates.changed(Updates::input_mode())
                    )]
                    set_visible: !model.updates.manual_sess_mode && !model.updates.is_input(),
                    #[track(model.updates.changed(Updates::active_session_id()))]
                    set_active_id: model.updates.active_session_id.as_deref(),
                    connect_changed[sender] => move |this| sender.input(
                        Self::Input::SessionChanged(this.active_id())
                    ),
                },
                #[template_child]
                session_entry {
                    #[track(
                        model.updates.changed(Updates::manual_sess_mode())
                        || model.updates.changed(Updates::input_mode())
                    )]
                    set_visible: model.updates.manual_sess_mode && !model.updates.is_input(),
                },
                #[template_child]
                input_label {
                    #[track(model.updates.changed(Updates::input_mode()))]
                    set_visible: model.updates.is_input(),
                    #[track(model.updates.changed(Updates::input_prompt()))]
                    set_label: &model.updates.input_prompt,
                },
                #[template_child]
                secret_entry {
                    #[track(model.updates.changed(Updates::input_mode()))]
                    set_visible: model.updates.input_mode == InputMode::Secret,
                    #[track(
                        model.updates.changed(Updates::input_mode())
                        && model.updates.input_mode == InputMode::Secret
                    )]
                    grab_focus: (),
                    #[track(model.updates.changed(Updates::input()))]
                    set_text: &model.updates.input,
                    connect_activate[
                        sender,
                        usernames_box = ui.usernames_box.clone(),
                        username_entry = ui.username_entry.clone(),
                        sessions_box = ui.sessions_box.clone(),
                        session_entry = ui.session_entry.clone(),
                    ] => move |this| {
                        sender.input(Self::Input::Login {
                            input: this.text().to_string(),
                            info: UserSessInfo::extract(
                                &usernames_box, &username_entry, &sessions_box, &session_entry
                            ),
                        })
                    }
                },
                #[template_child]
                visible_entry {
                    #[track(model.updates.changed(Updates::input_mode()))]
                    set_visible: model.updates.input_mode == InputMode::Visible,
                    #[track(
                        model.updates.changed(Updates::input_mode())
                        && model.updates.input_mode == InputMode::Visible
                    )]
                    grab_focus: (),
                    #[track(model.updates.changed(Updates::input()))]
                    set_text: &model.updates.input,
                    connect_activate[
                        sender,
                        usernames_box = ui.usernames_box.clone(),
                        username_entry = ui.username_entry.clone(),
                        sessions_box = ui.sessions_box.clone(),
                        session_entry = ui.session_entry.clone(),
                    ] => move |this| {
                        sender.input(Self::Input::Login {
                            input: this.text().to_string(),
                            info: UserSessInfo::extract(
                                &usernames_box, &username_entry, &sessions_box, &session_entry
                            ),
                        })
                    }
                },
                #[template_child]
                user_toggle {
                    #[track(model.updates.changed(Updates::input_mode()))]
                    set_sensitive: !model.updates.is_input(),
                    connect_clicked => Self::Input::ToggleManualUser,
                },
                #[template_child]
                sess_toggle {
                    #[track(model.updates.changed(Updates::input_mode()))]
                    set_visible: !model.updates.is_input(),
                    connect_clicked => Self::Input::ToggleManualSess,
                },
                #[template_child]
                cancel_button {
                    #[track(model.updates.changed(Updates::input_mode()))]
                    set_visible: model.updates.is_input(),
                    connect_clicked => Self::Input::Cancel,
                },
                #[template_child]
                login_button {
                    #[track(
                        model.updates.changed(Updates::input_mode())
                        && !model.updates.is_input()
                    )]
                    grab_focus: (),
                    connect_clicked[
                        sender,
                        secret_entry = ui.secret_entry.clone(),
                        visible_entry = ui.visible_entry.clone(),
                        usernames_box = ui.usernames_box.clone(),
                        username_entry = ui.username_entry.clone(),
                        sessions_box = ui.sessions_box.clone(),
                        session_entry = ui.session_entry.clone(),
                    ] => move |_| {
                        sender.input(Self::Input::Login {
                            input: if secret_entry.is_visible() {
                                // This should correspond to `InputMode::Secret`.
                                secret_entry.text().to_string()
                            } else if EntryExt::is_visible(&visible_entry) {
                                // This should correspond to `InputMode::Visible`.
                                visible_entry.text().to_string()
                            } else {
                                // This should correspond to `InputMode::None`.
                                String::new()
                            },
                            info: UserSessInfo::extract(
                                &usernames_box, &username_entry, &sessions_box, &session_entry
                            ),
                        })
                    }
                },
                #[template_child]
                notif_info {
                    #[track(model.updates.changed(Updates::notif_msg()))]
                    set_revealed: model.updates.notif_msg.is_some(),
                    #[track(model.updates.changed(Updates::notif_type()))]
                    set_message_type: model.updates.notif_type,
                },
                #[template_child]
                notif_label {
                    #[track(model.updates.changed(Updates::notif_msg()))]
                    set_label: model.updates.notif_msg.as_ref().unwrap_or(&"".to_string()),
                },
                #[template_child]
                reboot_button { connect_clicked => Self::Input::Reboot },
                #[template_child]
                poweroff_button { connect_clicked => Self::Input::PowerOff },
            }
        }
    }

    fn post_view() {
        if model.updates.changed(Updates::monitor()) {
            if let Some(monitor) = &model.updates.monitor {
                widgets.window.fullscreen_on_monitor(monitor);
                // For some reason, the GTK settings are reset when changing monitors, so re-apply them.
                setup_settings(self, &widgets.window);
            }
        }
        if model.updates.changed(Updates::background()) {
            apply_background(
                widgets,
                model.updates.background.as_ref(),
                model.updates.background_animate,
            );
        }
    }

    /// Initialize the greeter.
    async fn init(
        input: Self::Init,
        root: Self::Root,
        sender: AsyncComponentSender<Self>,
    ) -> AsyncComponentParts<Self> {
        let mut model = Self::new(&input.config_path, input.demo).await;
        let widgets = view_output!();

        let clock_pos = &model.config.widget.clock;

        widgets.ui.clock_frame.set_halign(clock_pos.halign);
        widgets.ui.clock_frame.set_valign(clock_pos.valign);

        // Make the notification bar permanently visible, since it was made invisible during init.
        // The actual visuals are controlled by `InfoBar::set_revealed`.
        widgets.ui.notif_info.set_visible(true);

        // cfg directives don't work inside Relm4 view! macro.
        let content_fit = match model.config.get_background_fit() {
            BgFit::Fill => gtk::ContentFit::Fill,
            BgFit::Contain => gtk::ContentFit::Contain,
            BgFit::Cover => gtk::ContentFit::Cover,
            BgFit::ScaleDown => gtk::ContentFit::ScaleDown,
        };
        widgets.ui.background_a.set_content_fit(content_fit);
        widgets.ui.background_b.set_content_fit(content_fit);

        // Drop the reference to the old background once a crossfade is done, so that the hidden
        // picture doesn't keep a stale frame (or a paused video) around.
        widgets.ui.background.connect_transition_running_notify({
            let pictures = [
                widgets.ui.background_a.clone(),
                widgets.ui.background_b.clone(),
            ];
            move |stack| {
                if stack.is_transition_running() {
                    return;
                }
                let visible = stack.visible_child();
                for picture in &pictures {
                    if visible.as_ref() != Some(picture.upcast_ref()) {
                        picture.set_paintable(None::<&Paintable>);
                    }
                }
            }
        });

        // Cancel any previous session, just in case someone started one.
        if let Err(err) = model.greetd_client.lock().await.cancel_session().await {
            warn!("Couldn't cancel greetd session: {err}");
        };

        model.choose_monitor(widgets.ui.display().name().as_str(), &sender);
        if let Some(monitor) = &model.updates.monitor {
            // The window needs to be manually fullscreened, since the monitor is `None` at widget
            // init.
            root.fullscreen_on_monitor(monitor);
        } else {
            // Couldn't choose a monitor, so let the compositor choose it for us.
            root.fullscreen();
        }

        // For some reason, the GTK settings are reset when changing monitors, so apply them after
        // full-screening.
        setup_settings(&model, &root);
        setup_users_sessions(&model, &widgets);

        // Load the background for the initially chosen session before showing the window, so that
        // the first frame already has the right background. Later session changes (including the
        // ones queued by `setup_users_sessions`) are handled by `SessionChanged`.
        let initial_session = widgets
            .ui
            .usernames_box
            .active_id()
            .and_then(|user| {
                model
                    .cache
                    .get_last_session(user.as_str())
                    .map(str::to_string)
            })
            .or_else(|| widgets.ui.sessions_box.active_id().map(|id| id.to_string()));
        model.init_background(initial_session).await;
        apply_background(&widgets, model.updates.background.as_ref(), false);

        if input.css_path.exists() {
            debug!("Loading custom CSS from file: {}", input.css_path.display());
            let provider = gtk::CssProvider::new();
            provider.load_from_path(input.css_path);
            gtk::style_context_add_provider_for_display(
                &widgets.ui.display(),
                &provider,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        };

        // Set the default behaviour of pressing the Return key to act like the login button.
        root.set_default_widget(Some(&widgets.ui.login_button));

        if let Some(user) = model.cache.get_last_user() {
            if model.config.skip_selection() && model.cache.has_last_session(user) {
                debug!("Skipping user & session selection and using those from the cache");
                // Queue up a login event after the Self::Input::UserChanged that will be fired by
                // setup_users_sessions (as sender.input queues). This way we avoid any race
                // conditions. Use cached values directly instead of extracting from widgets.
                let user = user.to_string();
                let last_session = model.cache.get_last_session(&user).unwrap().to_string();
                sender.input(Self::Input::Login {
                    input: String::new(),
                    info: UserSessInfo {
                        user_id: Some(user.into()),
                        user_text: GString::new(),
                        sess_id: Some(last_session.into()),
                        sess_text: GString::new(),
                    },
                });
            }
        }

        // Set window visible after all the setup is done.
        root.set_visible(true);
        // Restore the intended initial focus.
        widgets.ui.login_button.grab_focus();

        AsyncComponentParts { model, widgets }
    }

    async fn update(
        &mut self,
        msg: Self::Input,
        sender: AsyncComponentSender<Self>,
        _root: &Self::Root,
    ) {
        debug!("Got input message: {msg:?}");

        // Reset the tracker for update changes.
        self.updates.reset();

        match msg {
            Self::Input::Login { input, info } => {
                self.sess_info = Some(info);
                self.login_click_handler(&sender, input).await
            }
            Self::Input::Cancel => self.cancel_click_handler().await,
            Self::Input::UserChanged(info) => {
                self.sess_info = Some(info);
                self.user_change_handler();
            }
            Self::Input::ToggleManualUser => self
                .updates
                .set_manual_user_mode(!self.updates.manual_user_mode),
            Self::Input::SessionChanged(sess_id) => {
                self.session_change_handler(&sender, sess_id.map(|id| id.to_string()))
            }
            Self::Input::ToggleManualSess => {
                self.updates
                    .set_manual_sess_mode(!self.updates.manual_sess_mode);
                self.refresh_background(&sender);
            }
            Self::Input::Reboot => self.reboot_click_handler(&sender),
            Self::Input::PowerOff => self.poweroff_click_handler(&sender),
        }
    }

    /// Perform the requested changes when a background task sends a message.
    async fn update_cmd(
        &mut self,
        msg: Self::CommandOutput,
        sender: AsyncComponentSender<Self>,
        _root: &Self::Root,
    ) {
        debug!("Got command message: {msg:?}");

        // Reset the tracker for update changes.
        self.updates.reset();

        match msg {
            Self::CommandOutput::ClearNotif(version) => {
                if self.updates.notif_ver == version {
                    self.updates.set_notif_msg(None);
                }
            }
            Self::CommandOutput::HandleGreetdResponse(response) => {
                self.handle_greetd_response(&sender, response).await
            }
            Self::CommandOutput::MonitorRemoved(display_name) => {
                self.choose_monitor(display_name.as_str(), &sender)
            }
            Self::CommandOutput::BackgroundLoaded {
                generation,
                path,
                texture,
            } => self.background_loaded_handler(generation, path, texture),
        };
    }
}
