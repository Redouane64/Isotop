// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Windows and macOS. The library knows the layout of many controllers.

use crate::{Axis, Change, Report, send};
use gilrs::ev::filter::{Filter, axis_dpad_to_button};
use gilrs::{Button, EventType, GilrsBuilder};
use platform_api::ControllerButton;
use std::sync::mpsc::Sender;
use std::thread::sleep;
use std::time::Duration;

/// Goes on until nobody listens.
pub fn read(reports: &Sender<Report>) -> Result<(), String> {
    // `together` has a dead zone for both axes of a stick at once.
    let mut gilrs = GilrsBuilder::new()
        .with_default_filters(false)
        .set_update_state(false)
        .set_axis_to_btn(0.5, 0.4)
        .with_force_feedback(false)
        .build()
        .map_err(|error| error.to_string())?;
    loop {
        let event = gilrs.next_event_blocking(Some(Duration::from_secs(1)));
        let Some(event) = event.filter_ev(&axis_dpad_to_button, &mut gilrs) else {
            // Usually a second has passed. But if the thread of the library has ended, it
            // returns at once, every time.
            sleep(Duration::from_millis(5));
            continue;
        };
        gilrs.update(&event);
        let change = match event.event {
            EventType::ButtonPressed(which, _) => button(which).map(|b| Change::Button(b, true)),
            EventType::ButtonReleased(which, _) => button(which).map(|b| Change::Button(b, false)),
            EventType::AxisChanged(which, value, _) => axis(which, value),
            EventType::Connected => {
                tracing::info!("game controller found");
                None
            }
            EventType::Disconnected => {
                tracing::info!("game controller removed");
                Some(Change::Removed)
            }
            _ => None,
        };
        if let Some(change) = change
            && !send(reports, event.id.into(), change)
        {
            return Ok(());
        }
    }
}

fn button(button: Button) -> Option<ControllerButton> {
    Some(match button {
        Button::DPadUp => ControllerButton::Up,
        Button::DPadDown => ControllerButton::Down,
        Button::DPadLeft => ControllerButton::Left,
        Button::DPadRight => ControllerButton::Right,
        Button::South => ControllerButton::South,
        Button::East => ControllerButton::East,
        Button::West => ControllerButton::West,
        Button::North => ControllerButton::North,
        Button::LeftTrigger => ControllerButton::LeftShoulder,
        Button::RightTrigger => ControllerButton::RightShoulder,
        Button::LeftTrigger2 => ControllerButton::LeftTrigger,
        Button::RightTrigger2 => ControllerButton::RightTrigger,
        Button::LeftThumb => ControllerButton::LeftStick,
        Button::RightThumb => ControllerButton::RightStick,
        Button::Start => ControllerButton::Start,
        Button::Select => ControllerButton::Select,
        _ => return None,
    })
}

/// The library has up as positive.
fn axis(axis: gilrs::Axis, value: f32) -> Option<Change> {
    Some(match axis {
        gilrs::Axis::LeftStickX => Change::Axis(Axis::LeftX, value),
        gilrs::Axis::LeftStickY => Change::Axis(Axis::LeftY, -value),
        gilrs::Axis::RightStickX => Change::Axis(Axis::RightX, value),
        gilrs::Axis::RightStickY => Change::Axis(Axis::RightY, -value),
        _ => return None,
    })
}
