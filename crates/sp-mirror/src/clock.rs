//! The sender's clock: its times in one unit, whichever stream they came on, and which moment
//! on it each sample of its sound belongs to.
//!
//! Nothing here asks what time it is on this computer. Pictures and sound carry times on the
//! same clock, so putting them in step takes no other; SoftPresenter puts both on a clock of its
//! own that never jumps.
//!
//! Follows UxPlay's `lib/raop_ntp.c` and `lib/raop_rtp.c` (copyright (C) 2011-2012 Juho
//! Vähä-Herttua, (C) 2019 dsafa22, modified by Florian Draschbacher and F. Duncanh;
//! LGPL-2.1-or-later).

/// The seconds between 1900, where a time on the control and timing ports counts from, and
/// 1970. The same moment on the video stream comes without them.
const FROM_1900: u64 = 2_208_988_800;

/// A time as a sender writes it (seconds, then a fraction of 2^32) in nanoseconds, the same for
/// a picture and for a sound of the same moment: a time that counts from 1900 has those seconds
/// taken off. (Without them it counts from the sender's start, or from 1970, and is smaller.)
pub fn nanos(time: u64) -> u64 {
    let (seconds, fraction) = (time >> 32, time & 0xffff_ffff);
    let seconds = seconds.checked_sub(FROM_1900).unwrap_or(seconds);
    seconds * 1_000_000_000 + ((fraction * 1_000_000_000) >> 32)
}

/// How far from the last sync a sample may be and still be given a time: a sender says one about
/// every second, and sends sound at most two seconds before it is due.
const REACH_SECONDS: i64 = 30;

/// Which moment one sample of the sound belongs to, from a sync packet: the time of every other
/// follows by counting samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sync {
    rtp: u32,
    at: u64,
}

impl Sync {
    /// Reads a sync packet (`None` when it is none): the sample's number at byte 4, and its time
    /// at byte 8, both big end first.
    pub fn read(packet: &[u8]) -> Option<Sync> {
        if packet.len() < 20 || packet[0] & 0xc0 != 0x80 || packet[1] & 0x7f != 0x54 {
            return None;
        }
        let rtp = u32::from_be_bytes(packet[4..8].try_into().ok()?);
        let time = u64::from_be_bytes(packet[8..16].try_into().ok()?);
        (time != 0).then(|| Sync { rtp, at: nanos(time) })
    }

    /// When the sample with this number belongs, in nanoseconds on the sender's clock; 0 (not
    /// known) for one too far from the sync to be of the same count.
    pub fn stamp(&self, rtp: u32, rate: u32) -> u64 {
        // The numbers go round at 2^32: the difference is right across that.
        let samples = i64::from(rtp.wrapping_sub(self.rtp) as i32);
        let rate = i64::from(rate.max(1));
        if samples.abs() > REACH_SECONDS * rate {
            return 0;
        }
        self.at.checked_add_signed(samples * 1_000_000_000 / rate).unwrap_or(0)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn sync_packet(rtp: u32, time: u64) -> [u8; 20] {
        let mut packet = [0_u8; 20];
        packet[..2].copy_from_slice(&[0x80, 0xd4]);
        packet[4..8].copy_from_slice(&rtp.to_be_bytes());
        packet[8..16].copy_from_slice(&time.to_be_bytes());
        packet[16..].copy_from_slice(&rtp.wrapping_add(7497).to_be_bytes());
        packet
    }

    #[test]
    fn a_picture_and_a_sound_of_the_same_moment_get_the_same_time() {
        // Half a second past 100 on the sender's clock: a picture says so as it is, a sync
        // packet with the seconds from 1900 to 1970 added.
        let picture = (100_u64 << 32) | 0x8000_0000;
        let sound = ((100 + FROM_1900) << 32) | 0x8000_0000;
        assert_eq!(nanos(picture), 100_500_000_000);
        assert_eq!(nanos(sound), 100_500_000_000);
        // Whatever a stranger writes there is a number and no more.
        assert!(nanos(u64::MAX) < u64::MAX);
        assert_eq!(nanos(0), 0);
    }

    #[test]
    fn a_sample_is_timed_by_counting_from_the_sync_across_the_numbers_going_round() {
        let sync = Sync::read(&sync_packet(u32::MAX - 99, (100 + FROM_1900) << 32)).unwrap();
        assert_eq!(sync.stamp(u32::MAX - 99, 44_100), 100_000_000_000);
        // A second later: the number has gone round.
        assert_eq!(sync.stamp(44_000, 44_100), 101_000_000_000);
        assert_eq!(sync.stamp((u32::MAX - 99).wrapping_sub(44_100), 44_100), 99_000_000_000);
        // One that can't be of the same count is not timed at all.
        assert_eq!(sync.stamp(1 << 30, 44_100), 0);
        // Nor before the clock began.
        let early = Sync::read(&sync_packet(50_000, 1)).unwrap();
        assert_eq!(early.stamp(0, 44_100), 0);
    }

    #[test]
    fn only_a_whole_sync_packet_is_read() {
        let packet = sync_packet(1, 1 << 32);
        assert!(Sync::read(&packet).is_some());
        for len in 0..20 {
            assert!(Sync::read(&packet[..len]).is_none());
        }
        let mut other = packet;
        other[1] = 0xd6;
        assert!(Sync::read(&other).is_none());
        assert!(Sync::read(&sync_packet(1, 0)).is_none(), "a time of nothing is none");
    }
}
