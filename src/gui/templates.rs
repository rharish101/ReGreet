// SPDX-FileCopyrightText: 2022 The ReGreet Authors
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! Templates for various GUI components
#![allow(dead_code)] // Silence dead code warnings for UI code that isn't dead

use gettextrs::gettext;
use gtk::prelude::*;
use relm4::{RelmWidgetExt, WidgetTemplate, gtk};

/// Button that ends the greeter (eg. Reboot)
#[relm4::widget_template(pub)]
impl WidgetTemplate for EndButton {
    view! {
        gtk::Button {
            set_focusable: true,
            add_css_class: "destructive-action",
        }
    }
}

/// Label for an entry/combo box
#[relm4::widget_template(pub)]
impl WidgetTemplate for EntryLabel {
    view! {
        gtk::Label {
            set_width_request: 100,
            set_xalign: 1.0,
        }
    }
}

/// Main UI of the greeter
#[relm4::widget_template(pub)]
impl WidgetTemplate for Ui {
    view! {
        gtk::Overlay {
            /// Background image/video
            #[name = "background"]
            gtk::Picture,

            /// Main login box
            #[name = "login_frame"]
            add_overlay = &gtk::Frame {
                set_halign: gtk::Align::Center,
                set_valign: gtk::Align::Center,
                add_css_class: "background",

                gtk::Grid {
                    set_column_spacing: 15,
                    set_margin_bottom: 15,
                    set_margin_end: 15,
                    set_margin_start: 15,
                    set_margin_top: 15,
                    set_row_spacing: 15,
                    set_width_request: 500,

                    /// Widget to display messages to the user
                    #[name = "message_label"]
                    attach[0, 0, 3, 1] = &gtk::Label {
                        set_margin_bottom: 15,

                        // Format all messages in boldface.
                        #[wrap(Some)]
                        set_attributes = &gtk::pango::AttrList {
                            insert: {
                                let mut font_desc = gtk::pango::FontDescription::new();
                                font_desc.set_weight(gtk::pango::Weight::Bold);
                                gtk::pango::AttrFontDesc::new(&font_desc)
                            },
                        },
                    },

                    #[template]
                    attach[0, 1, 1, 1] = &EntryLabel {
                        set_label: &gettext("User:"),
                        set_height_request: 45,
                    },

                    /// Label for the sessions widget
                    #[name = "session_label"]
                    #[template]
                    attach[0, 2, 1, 1] = &EntryLabel {
                        set_label: &gettext("Session:"),
                        set_height_request: 45,
                    },

                    /// Widget containing the usernames
                    #[name = "usernames_box"]
                    attach[1, 1, 1, 1] = &gtk::ComboBoxText { set_hexpand: true },

                    /// Widget where the user enters the username
                    #[name = "username_entry"]
                    attach[1, 1, 1, 1] = &gtk::Entry { set_hexpand: true },

                    /// Widget containing the sessions
                    #[name = "sessions_box"]
                    attach[1, 2, 1, 1] = &gtk::ComboBoxText,

                    /// Widget where the user enters the session
                    #[name = "session_entry"]
                    attach[1, 2, 1, 1] = &gtk::Entry,

                    /// Label for the password widget
                    #[name = "input_label"]
                    #[template]
                    attach[0, 2, 1, 1] = &EntryLabel {
                        set_height_request: 45,
                    },

                    /// Widget where the user enters a secret
                    #[name = "secret_entry"]
                    attach[1, 2, 1, 1] = &gtk::PasswordEntry { set_show_peek_icon: true },

                    /// Widget where the user enters something visible
                    #[name = "visible_entry"]
                    attach[1, 2, 1, 1] = &gtk::Entry,

                    /// Button to toggle manual user entry
                    #[name = "user_toggle"]
                    attach[2, 1, 1, 1] = &gtk::ToggleButton {
                        set_icon_name: "document-edit-symbolic",
                        set_tooltip_text: Some(&gettext("Manually enter username")),
                    },

                    /// Button to toggle manual session entry
                    #[name = "sess_toggle"]
                    attach[2, 2, 1, 1] = &gtk::ToggleButton {
                        set_icon_name: "document-edit-symbolic",
                        set_tooltip_text: Some(&gettext("Manually enter session command")),
                    },

                    /// Collection of action buttons (eg. Login)
                    attach[1, 3, 2, 1] = &gtk::Box {
                        set_halign: gtk::Align::End,
                        set_spacing: 15,

                        /// Button to cancel password entry
                        #[name = "cancel_button"]
                        gtk::Button {
                            set_focusable: true,
                            set_label: &gettext("Cancel"),
                        },

                        /// Button to enter the password and login
                        #[name = "login_button"]
                        gtk::Button {
                            set_focusable: true,
                            set_label: &gettext("Login"),
                            set_receives_default: true,
                            add_css_class: "suggested-action",
                        },
                    },
                },
            },

            /// Clock widget
            #[name = "clock_frame"]
            add_overlay = &gtk::Frame {
                set_halign: gtk::Align::Center,
                set_valign: gtk::Align::Start,

                add_css_class: "background",
                add_css_class: "widget-clock",

                // Make it fit cleanly onto the top edge of the screen.
                inline_css: "
                    border-top-right-radius: 0px;
                    border-top-left-radius: 0px;
                    border-top-width: 0px;
                ",
            },

            /// Collection of widgets appearing at the bottom
            #[name = "bottom_box"]
            add_overlay = &gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_halign: gtk::Align::Center,
                set_valign: gtk::Align::End,
                set_margin_bottom: 15,
                set_spacing: 15,

                gtk::Frame {
                    inline_css: "
                        border: none;
                    ",

                    /// Notification bar for messages
                    #[name = "notif_info"]
                    gtk::InfoBar {
                        // During init, the info bar closing animation is shown. To hide that, make
                        // it invisible. Later, the code will permanently make it visible, so that
                        // `InfoBar::set_revealed` will work properly with animations.
                        set_visible: false,
                        set_message_type: gtk::MessageType::Info,

                        /// The actual notification message
                        #[name = "notif_label"]
                        gtk::Label {
                            set_halign: gtk::Align::Center,
                            set_margin_top: 10,
                            set_margin_bottom: 10,
                            set_margin_start: 10,
                            set_margin_end: 10,
                        },
                    }
                },

                /// Collection of buttons that close the greeter (eg. Reboot)
                gtk::Box {
                    set_halign: gtk::Align::Center,
                    set_homogeneous: true,
                    set_spacing: 15,

                    /// Button to reboot
                    #[name = "reboot_button"]
                    #[template]
                    EndButton { set_label: &gettext("Reboot") },

                    /// Button to power-off
                    #[name = "poweroff_button"]
                    #[template]
                    EndButton { set_label: &gettext("Power Off") },
                },
            },
        }
    }
}

impl Ui {
    /// Put the existing overlay widgets into a shared vertical column.
    pub fn use_left_column(&self) {
        self.remove_overlay(&self.clock_frame);
        self.remove_overlay(&self.login_frame);
        self.remove_overlay(&self.bottom_box);

        let column = gtk::CenterBox::new();
        column.set_orientation(gtk::Orientation::Vertical);
        column.set_halign(gtk::Align::Start);
        column.set_valign(gtk::Align::Fill);
        column.set_margin_start(15);
        column.add_css_class("login-column");
        column.set_start_widget(Some(&self.clock_frame));
        column.set_center_widget(Some(&self.login_frame));
        column.set_end_widget(Some(&self.bottom_box));

        self.add_overlay(&column);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a graphical display"]
    fn left_column_reparents_existing_widgets() {
        gtk::init().unwrap();
        let ui = Ui::init(());
        let overlay = ui.upcast_ref::<gtk::Widget>();
        for widget in [
            ui.clock_frame.upcast_ref::<gtk::Widget>(),
            ui.login_frame.upcast_ref(),
            ui.bottom_box.upcast_ref(),
        ] {
            assert_eq!(widget.parent().as_ref(), Some(overlay));
        }
        let login_parent = ui.login_button.parent();
        let reboot_parent = ui.reboot_button.parent();
        let poweroff_parent = ui.poweroff_button.parent();

        ui.use_left_column();

        let column = ui
            .clock_frame
            .parent()
            .unwrap()
            .downcast::<gtk::CenterBox>()
            .unwrap();
        assert_eq!(column.parent().as_ref(), Some(overlay));
        assert_eq!(column.orientation(), gtk::Orientation::Vertical);
        assert_eq!(column.halign(), gtk::Align::Start);
        assert_eq!(column.valign(), gtk::Align::Fill);
        assert_eq!(
            column.start_widget().as_ref(),
            Some(ui.clock_frame.upcast_ref())
        );
        assert_eq!(
            column.center_widget().as_ref(),
            Some(ui.login_frame.upcast_ref())
        );
        assert_eq!(
            column.end_widget().as_ref(),
            Some(ui.bottom_box.upcast_ref())
        );
        assert_eq!(ui.login_button.parent(), login_parent);
        assert_eq!(ui.reboot_button.parent(), reboot_parent);
        assert_eq!(ui.poweroff_button.parent(), poweroff_parent);
        assert_eq!(ui.background.parent().as_ref(), Some(overlay));
    }
}
