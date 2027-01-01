// SPDX-License-Identifier: GPL-3.0-or-later
//! The messages about a booking (docs/specs/circulation/bookings.md, section 6).

use serde::{Deserialize, Serialize};

/// A message to the patron of a booking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum BookingNotice {
    /// It was made (Koha: `BOOKING_CONFIRMATION`).
    Made,
    /// Its days or its branch changed (Koha: `BOOKING_MODIFICATION`).
    Changed,
    /// It was cancelled (Koha: `BOOKING_CANCELLATION`).
    Cancelled,
}

impl BookingNotice {
    /// Its name where it is stored, which is Koha's.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Made => "BOOKING_CONFIRMATION",
            Self::Changed => "BOOKING_MODIFICATION",
            Self::Cancelled => "BOOKING_CANCELLATION",
        }
    }
}
