// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

mod conversations;
mod maps;
mod packets;

use crate::Target;

pub static TARGETS: &[Target] = &[
    maps::TEXT,
    maps::BUILD,
    maps::PHYSICS,
    packets::TO_SERVER,
    packets::TO_CLIENT,
    packets::UDP,
    conversations::SERVER,
    conversations::CLIENT,
];
