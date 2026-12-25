//! Whether a point another tool gives a photo is the camera's own or a
//! position set by hand (§1070, §1071).
//!
//! Lightroom and other tools copy the camera's GPS into the XMP they
//! write and into their catalogs. Read as a hand-set position, that
//! copy would drop the place names looked up for the camera's position
//! and turn the tool's own names into typed ones. The XMP reader and
//! the Lightroom catalog import both decide it here.

use greycard_core::geo::Gps;

use super::{Meta, Place};

/// The camera's EXIF GPS, as far as the caller knows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CameraPoint {
    /// The camera recorded this point.
    At(Gps),
    /// The camera recorded no GPS.
    Nowhere,
    /// Unknown, because the file was not read or could not be read.
    Unread,
}

impl From<Option<Gps>> for CameraPoint {
    /// The GPS a read of the file gave.
    fn from(gps: Option<Gps>) -> CameraPoint {
        gps.map_or(CameraPoint::Nowhere, CameraPoint::At)
    }
}

impl Meta {
    /// The position this photo has once another tool says it is at
    /// `at`: its own when `at` is the point it already has or the
    /// camera's point, and `at` set by hand otherwise.
    ///
    /// `camera` is asked only when the photo has no position set by
    /// hand, so a caller can read the file there. A position removed
    /// here stays removed when `at` is only the camera's point. When
    /// the camera's GPS is unknown, `at` is taken as set by hand,
    /// with two exceptions. Names already looked up for the camera's
    /// position mean the camera has a GPS, so `at` is most likely a
    /// copy of it. And a removed position stays removed, since
    /// bringing back a point the user took off is worse than missing
    /// one another tool set. A caller that can read the file for a
    /// removed position should, so that such a point is not missed.
    pub fn position_from(&self, at: Gps, camera: impl FnOnce() -> CameraPoint) -> Option<Place> {
        let moves = match self.position {
            None | Some(Place::Withheld) => match camera() {
                CameraPoint::At(own) => !own.is_near(at),
                CameraPoint::Nowhere => true,
                CameraPoint::Unread => self.position.is_none() && self.found().is_none(),
            },
            Some(Place::At(own)) => !Gps::from(own).is_same(at),
        };
        if moves {
            Some(Place::At(at.into()))
        } else {
            self.position
        }
    }

    /// Sets the position another tool gave, as [`Meta::position_from`]
    /// or [`Meta::position_taken_from`] decided it. Returns whether
    /// anything changed.
    ///
    /// A point set by hand here that the tool only wrote again in its
    /// own notation, within [`Gps::NEAR`] of the one held, is the same
    /// place: the tool's numbers are taken, and the names looked up for
    /// the point stay with it. The altitude held stays when the tool
    /// gives none. Any other change is [`Meta::set_position`]'s, which
    /// drops the names.
    pub fn set_position_said(&mut self, to: Option<Place>) -> bool {
        let (Some(Place::At(own)), Some(Place::At(at))) = (self.position, to) else {
            return self.set_position(to);
        };
        let (own, at) = (Gps::from(own), Gps::from(at));
        if !own.is_near(at) {
            return self.set_position(to);
        }
        let to = Some(Place::At(
            Gps {
                alt: at.alt.or(own.alt),
                ..at
            }
            .into(),
        ));
        if let Some(found) = &mut self.place_found
            && found.of == self.position
        {
            found.of = to;
        }
        std::mem::replace(&mut self.position, to) != to
    }

    /// [`Meta::position_from`] for a source that takes the photo's
    /// position over, with the camera's GPS already in hand: a
    /// Lightroom catalog.
    ///
    /// A position set by hand here becomes the camera's again when
    /// `at` is the camera's point, since the source then says the photo
    /// is where the camera put it. A source that keeps no altitude
    /// gives `at` without one, and the photo's own point then stays
    /// when `at` is that point.
    pub fn position_taken_from(&self, at: Gps, camera: CameraPoint) -> Option<Place> {
        match (self.position, camera) {
            (Some(Place::At(_)), CameraPoint::At(own)) if own.is_near(at) => None,
            (Some(Place::At(own)), _)
                if at.alt.is_none() && Gps::from(own).is_within(at, Gps::SAME) =>
            {
                self.position
            }
            _ => self.position_from(at, || camera),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Found;
    use super::*;

    /// A position removed here.
    const GONE: Option<Place> = Some(Place::Withheld);

    /// A position set by hand.
    fn set(at: Gps) -> Option<Place> {
        Some(Place::At(at.into()))
    }

    fn at(lat: f64, lon: f64, alt: Option<f64>) -> Gps {
        Gps::new(lat, lon, alt).unwrap()
    }

    fn named(position: Option<Place>) -> Meta {
        let mut m = Meta::default();
        m.set_position(position);
        assert!(m.set_found(Found {
            of: position,
            names: crate::meta::PlaceNames {
                city: "Bergen".into(),
                ..Default::default()
            },
            ..Found::default()
        }));
        m
    }

    #[test]
    fn a_tools_point_is_the_cameras_or_set_by_hand() {
        let point = at(60.39, 5.32, None);
        let near = at(60.390001, 5.320001, Some(12.0));
        let far = at(61.0, 5.32, None);
        let fresh = Meta::default();
        let from = |m: &Meta, camera| m.position_from(point, || camera);
        assert_eq!(from(&fresh, CameraPoint::At(near)), None);
        assert_eq!(from(&fresh, CameraPoint::At(far)), set(point));
        assert_eq!(from(&fresh, CameraPoint::Nowhere), set(point));
        // Unknown: set by hand, unless names say the camera has a GPS.
        assert_eq!(from(&fresh, CameraPoint::Unread), set(point));
        let looked_up = named(None);
        assert_eq!(from(&looked_up, CameraPoint::Unread), None);
        // Removed stays removed for the camera's point alone.
        let mut removed = Meta::default();
        removed.set_position(GONE);
        assert_eq!(from(&removed, CameraPoint::At(near)), GONE);
        assert_eq!(from(&removed, CameraPoint::Nowhere), set(point));
        assert_eq!(from(&removed, CameraPoint::Unread), GONE);
        // A position set by hand: the camera is not asked.
        let mut held = Meta::default();
        held.set_position(set(point));
        let unasked = || -> CameraPoint { panic!("the camera was asked") };
        assert_eq!(held.position_from(point, unasked), set(point));
        assert_eq!(held.position_from(far, unasked), set(far));
    }

    #[test]
    fn a_point_set_by_hand_and_written_again_keeps_its_names() {
        let own = at(60.39, 5.32, Some(12.0));
        let mut m = named(set(own));
        // Rounded and without its altitude, as another tool wrote it.
        let rounded = at(60.390004, 5.319997, None);
        let to = m.position_from(rounded, || panic!("the camera was asked"));
        assert!(m.set_position_said(to));
        let now = set(at(60.390004, 5.319997, Some(12.0)));
        assert_eq!(m.position, now, "the tool's numbers, our altitude");
        assert_eq!(m.found().map(|f| f.names.city.as_str()), Some("Bergen"));
        assert!(!m.set_position_said(now), "nothing to change");
        // Moved further than a rewrite would: the names go.
        assert!(m.set_position_said(set(at(60.40, 5.32, None))));
        assert_eq!(m.place_found, None);
        // And any other change is `set_position`'s.
        let mut m = named(set(own));
        assert!(m.set_position_said(None));
        assert_eq!((m.position, &m.place_found), (None, &None));
    }

    #[test]
    fn a_source_that_takes_the_position_over_returns_it_to_the_camera() {
        let point = at(60.39, 5.32, None);
        let near = at(60.390001, 5.320001, None);
        let mut moved = Meta::default();
        moved.set_position(set(at(61.0, 5.32, None)));
        assert_eq!(
            moved.position_taken_from(point, CameraPoint::At(near)),
            None
        );
        assert_eq!(
            moved.position_taken_from(point, CameraPoint::Nowhere),
            set(point)
        );
        // The photo's own point keeps its altitude, across the date
        // line too.
        for lon in [5.32, 180.0] {
            let high = set(at(60.39, lon, Some(40.0)));
            let mut held = Meta::default();
            held.set_position(high);
            let bare = at(60.39, if lon == 180.0 { -180.0 } else { lon }, None);
            assert_eq!(held.position_taken_from(bare, CameraPoint::Nowhere), high);
        }
        // With no position set by hand it is `position_from`.
        let fresh = Meta::default();
        assert_eq!(
            fresh.position_taken_from(point, CameraPoint::At(near)),
            None
        );
    }
}
