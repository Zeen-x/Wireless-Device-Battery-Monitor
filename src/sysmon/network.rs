use std::collections::HashMap;
use std::time::{Duration, Instant};

use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;

/// Octets on each physical interface, keyed by interface LUID so enumeration order is irrelevant.
type Counters = HashMap<u64, (u64, u64)>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NetworkRate {
    pub upload: u64,
    pub download: u64,
}

#[derive(Default)]
pub(super) struct NetworkSampler {
    previous: Option<(Instant, Counters)>,
}

impl NetworkSampler {
    pub(super) fn sample(&mut self) -> Option<NetworkRate> {
        let previous = self.previous.take();
        let counters = interface_counters()?;
        let now = Instant::now();
        let result = previous.and_then(|(at, old)| rate(&old, &counters, now - at));
        self.previous = Some((now, counters));
        result
    }
}

fn interface_counters() -> Option<Counters> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    unsafe {
        GetIfTable2(&mut table).ok().ok()?;
        // Table is a variable-length array allocated by IP Helper. Copy only the counters
        // before releasing it. HardwareInterface is bit 0 of InterfaceAndOperStatusFlags.
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let counters = rows.iter()
            .filter(|row| row.OperStatus == IfOperStatusUp && row.InterfaceAndOperStatusFlags._bitfield & 1 != 0)
            .map(|row| (row.InterfaceLuid.Value, (row.OutOctets, row.InOctets)))
            .collect();
        FreeMibTable(table.cast());
        Some(counters)
    }
}

fn rate(before: &Counters, after: &Counters, elapsed: Duration) -> Option<NetworkRate> {
    // Discard a sleep/resume interval and wait for a fresh pair of samples.
    if elapsed.is_zero() || elapsed > Duration::from_secs(10) {
        return None;
    }
    let mut total = None;
    for (id, &(sent, received)) in after {
        if let Some(&(old_sent, old_received)) = before.get(id)
            && let (Some(up), Some(down)) = (sent.checked_sub(old_sent), received.checked_sub(old_received))
        {
            let (tx, rx) = total.get_or_insert((0u64, 0u64));
            *tx = tx.saturating_add(up);
            *rx = rx.saturating_add(down);
        }
    }
    let (up, down) = total?;
    let per_second = |bytes: u64| (bytes as f64 / elapsed.as_secs_f64()).round() as u64;
    Some(NetworkRate { upload: per_second(up), download: per_second(down) })
}

pub fn format_rate(bytes: u64) -> String {
    let mut value = bytes as f64;
    for unit in ["B/s", "KB/s", "MB/s", "GB/s", "TB/s"] {
        if value < 999.5 || unit == "TB/s" {
            return if value < 10.0 && unit != "B/s" {
                format!("{value:.1} {unit}")
            } else {
                format!("{value:.0} {unit}")
            };
        }
        value /= 1000.0;
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_new_removed_and_reset_adapters() {
        let old = Counters::from([(1, (12, 22)), (2, (3000, 5000)), (3, (20, 30)), (5, (0, 0))]);
        let new = Counters::from([(1, (52, 102)), (2, (0, 30)), (4, (99999, 99999)), (5, (10, 30))]);
        assert_eq!(rate(&old, &new, Duration::from_secs(2)), Some(NetworkRate { upload: 25, download: 55 }));
        assert_eq!(rate(&new, &new, Duration::from_secs(2)), Some(NetworkRate { upload: 0, download: 0 }));
        assert_eq!(rate(&old, &new, Duration::from_secs(60)), None);
        assert_eq!(rate(&Counters::new(), &new, Duration::from_secs(1)), None);
    }

    #[test]
    fn units_are_bytes_per_second() {
        assert_eq!(format_rate(0), "0 B/s");
        assert_eq!(format_rate(42_300), "42 KB/s");
        assert_eq!(format_rate(3_500_000), "3.5 MB/s");
        assert_eq!(format_rate(1_200_000_000), "1.2 GB/s");
    }
}
