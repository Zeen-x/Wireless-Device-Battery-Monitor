use super::*;

impl App {
    pub(super) fn render_network_card(&self, d: &DeviceStatus) -> (i32, i32, Vec<u32>) {
        let scale = self.scale();
        let px = |v: f32| (v * scale).round() as i32;
        let light = self.light;
        let fg = if light { rgb(22, 24, 27) } else { rgb(245, 245, 245) };
        let dim = if light { rgb(89, 93, 99) } else { rgb(183, 187, 194) };
        let grid = if light { rgb(206, 210, 215) } else { rgb(78, 83, 89) };
        let upload = if light { rgb(0, 95, 170) } else { rgb(101, 188, 255) };
        let download = if light { rgb(160, 68, 0) } else { rgb(255, 174, 98) };
        let f = self.fonts.as_ref().expect("render_card initialises fonts");
        let (w, h, pad) = (px(332.0), px(220.0), px(16.0));
        let mut cv = Canvas { w, h, px: vec![0; (w * h) as usize] };
        cv.draw(&mask(&d.name, f.card_name, light), pad, pad, fg, 255);
        for (i, (name, colour, rate)) in [
            (tr("Upload"), upload, self.network_rate.map(|r| r.upload)),
            (tr("Download"), download, self.network_rate.map(|r| r.download)),
        ].into_iter().enumerate() {
            let x = if i == 0 { pad } else { w / 2 };
            let y = px(46.0);
            cv.draw(&network_icon(i == 0, px(16.0)), x, y, colour, 255);
            cv.draw(&mask(&name, f.card_small, light), x + px(22.0), y, dim, 255);
            let value = rate.map(format_rate).unwrap_or_else(|| "—".into());
            cv.draw(&mask(&value, f.card_name, light), x, px(64.0), colour, 255);
        }
        let now = Instant::now();
        let samples = self.network_log.iter().filter(|(at, _)| now.saturating_duration_since(*at) <= NETWORK_WINDOW);
        let peak = samples.clone().filter_map(|(_, r)| *r).map(|r| r.upload.max(r.download)).max().unwrap_or(0);
        let ceiling = chart_ceiling(peak);
        let (x0, x1, y0, y1) = (pad + px(62.0), w - pad, px(97.0), px(181.0));
        for (y, value) in [(y0, ceiling), ((y0 + y1) / 2, ceiling / 2), (y1, 0)] {
            let label = mask(&format_rate(value), f.card_small, light);
            cv.draw(&label, x0 - px(7.0) - label.w, y - label.h / 2, dim, 255);
            cv.line(x0, y, x1, y, 1, grid);
        }
        let lw = px(1.5).max(1);
        let mut last = None;
        for &(at, rate) in samples {
            let Some(rate) = rate else { last = None; continue };
            let age = now.saturating_duration_since(at).as_secs_f64() / NETWORK_WINDOW.as_secs_f64();
            let x = x1 - (age * f64::from(x1 - x0)).round() as i32;
            let y = |v: u64| y1 - (v as f64 / ceiling as f64 * f64::from(y1 - y0)).round() as i32;
            let (up, down) = (y(rate.upload), y(rate.download));
            if let Some((prev_at, prev_x, prev_up, prev_down)) = last
                && at.saturating_duration_since(prev_at) <= Duration::from_millis(3 * batteryhub::sysmon::INTERVAL_MS)
            {
                cv.line(prev_x, prev_up, x, up, lw, upload);
                cv.line(prev_x, prev_down, x, down, lw, download);
            } else {
                cv.disc(x, up, lw, upload);
                cv.disc(x, down, lw, download);
            }
            last = Some((at, x, up, down));
        }
        cv.draw(&mask(&tr("Last 5 minutes"), f.card_small, light), x0, y1 + px(12.0), dim, 255);
        let end = mask(&tr("Now"), f.card_small, light);
        cv.draw(&end, x1 - end.w, y1 + px(12.0), dim, 255);
        (w, h, cv.px)
    }
}

/// A common 1/2/5/10 scale for both byte-per-second series.
fn chart_ceiling(peak: u64) -> u64 {
    let peak = peak.max(1000);
    let unit = 10u64.pow(peak.ilog10());
    [1, 2, 5, 10].map(|n| unit.saturating_mul(n)).into_iter().find(|&v| v >= peak).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chart_covers_both_idle_and_high_throughput() {
        assert_eq!(chart_ceiling(0), 1000);
        assert_eq!(chart_ceiling(5000), 5000);
        assert_eq!(chart_ceiling(5010), 10000);
        assert_eq!(chart_ceiling(u64::MAX), u64::MAX);
    }
}
