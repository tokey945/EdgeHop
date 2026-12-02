use crate::wire::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub gain_ppm: i32,
}
impl Rect {
    fn clamp(self, (x, y): (i32, i32)) -> (i32, i32) {
        (
            x.clamp(self.left, self.right - 1),
            y.clamp(self.top, self.bottom - 1),
        )
    }
    fn edge(self, side: i32) -> i32 {
        if side < 0 {
            self.left
        } else {
            self.right - 1
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Desktop(Vec<Rect>);
use std::ffi::c_void;
extern "C" {
    fn km_screens(context: *mut c_void, add: extern "C" fn(*mut c_void, Rect)) -> i32;
}
extern "C" fn collect(ctx: *mut c_void, rect: Rect) {
    unsafe { (*ctx.cast::<Vec<Rect>>()).push(rect) }
}
impl Desktop {
    pub fn read() -> Result<Self> {
        let mut rects = Vec::<Rect>::new();
        if unsafe { km_screens((&raw mut rects).cast(), collect) } == 0
            || rects.is_empty()
            || rects
                .iter()
                .any(|r| r.right - r.left < 3 || r.bottom - r.top < 3)
        {
            return Err("无法读取屏幕布局，请检查显示器连接后重试".into());
        }
        rects.sort_by_key(|r| (r.top, r.left, r.bottom, r.right));
        rects.dedup();
        Ok(Self(rects))
    }
    fn outer(&self, side: i32) -> impl Iterator<Item = &Rect> {
        let x = if side < 0 {
            self.0.iter().map(|r| r.left).min()
        } else {
            self.0.iter().map(|r| r.right - 1).max()
        }
        .unwrap();
        self.0.iter().filter(move |r| r.edge(side) == x)
    }
    fn span(&self, side: i32) -> i32 {
        self.outer(side).map(|r| r.bottom - r.top).sum()
    }
    pub fn entry(&self, side: i32, ratio: i32) -> (i32, i32) {
        let mut offset = from_ratio(ratio, self.span(side));
        for r in self.outer(side) {
            let height = r.bottom - r.top;
            if offset < height {
                return (r.edge(side) - side, r.top + offset);
            }
            offset -= height;
        }
        unreachable!("normalized entry falls within outer edge")
    }
    pub fn crossing(&self, side: i32, (x, y): (i32, i32)) -> Option<i32> {
        let mut offset = 0;
        for r in self.outer(side) {
            let outside = if side < 0 {
                x <= r.left
            } else {
                x >= r.right - 1
            };
            if outside && (r.top..r.bottom).contains(&y) {
                return Some(ratio(offset + y - r.top, self.span(side)));
            }
            offset += r.bottom - r.top;
        }
        None
    }
    fn screen_at(&self, p: (i32, i32)) -> Option<&Rect> {
        self.0.iter().find(|r| r.clamp(p) == p)
    }
    pub fn scaled_motion(
        &self,
        p: (i32, i32),
        delta: [i32; 2],
        remainder: &mut [i64; 2],
    ) -> [i32; 2] {
        let gain = i64::from(self.screen_at(p).map_or(1_000_000, |r| r.gain_ppm));
        std::array::from_fn(|i| {
            let amount = i64::from(delta[i]) * gain + remainder[i];
            remainder[i] = amount % 1_000_000;
            (amount / 1_000_000).clamp(i32::MIN as i64, i32::MAX as i64) as i32
        })
    }
    pub fn advance(&self, p: (i32, i32), dx: i32, dy: i32) -> (i32, i32) {
        let target = (p.0.saturating_add(dx), p.1.saturating_add(dy));
        if self.screen_at(target).is_some() {
            return target;
        }
        // At an offset seam, keep the cursor on its screen when it points into a gap.
        self.screen_at(p).unwrap_or(&self.0[0]).clamp(target)
    }
    #[cfg(windows)]
    pub fn center(&self, p: (i32, i32)) -> (i32, i32) {
        let r = self.screen_at(p).unwrap_or(&self.0[0]);
        (
            r.left + (r.right - r.left) / 2,
            r.top + (r.bottom - r.top) / 2,
        )
    }
    #[cfg(test)]
    pub fn single(w: i32, h: i32) -> Self {
        Self(vec![Rect {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
            gain_ppm: 1000000,
        }])
    }
}
pub fn from_ratio(y: i32, h: i32) -> i32 {
    ((i64::from(y.clamp(0, 10000)) * i64::from(h - 1) + 5000) / 10000) as i32
}
pub fn ratio(y: i32, h: i32) -> i32 {
    (10000 * i64::from(y) / i64::from(h - 1)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slow_motion_preserves_subpoint_distance() {
        let mut d = Desktop::single(1000, 1000);
        d.0[0].gain_ppm = 690000;
        let mut rem = [0; 2];
        let mut sum = [0; 2];
        for _ in 0..100 {
            let v = d.scaled_motion((100, 100), [1, -1], &mut rem);
            sum[0] += v[0];
            sum[1] += v[1];
        }
        assert_eq!(sum, [69, -69]);
        assert_eq!(rem, [0; 2]);
    }
    #[test]
    fn negative_origin_and_internal_seam() {
        let d = Desktop(vec![
            Rect {
                left: -1920,
                top: -59,
                right: 0,
                bottom: 1021,
                gain_ppm: 1000000,
            },
            Rect {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
                gain_ppm: 1000000,
            },
        ]);
        assert_eq!(d.crossing(1, (-1, 500)), None);
        assert_eq!(d.advance((-2, 500), 5, 0), (3, 500));
        assert_eq!(d.crossing(-1, (-1920, -59)), Some(0));
        assert_eq!(d.entry(-1, 10000), (-1919, 1020));
        assert_eq!(d.advance((20, 0), 0, -200), (20, 0));
    }
    #[test]
    fn stacked_outer_edges_skip_empty_vertical_space() {
        let d = Desktop(vec![
            Rect {
                left: 0,
                top: 0,
                right: 800,
                bottom: 500,
                gain_ppm: 1000000,
            },
            Rect {
                left: 0,
                top: 550,
                right: 800,
                bottom: 1050,
                gain_ppm: 1000000,
            },
        ]);
        let p = d.entry(1, 5005);
        assert_eq!(p, (798, 550));
        assert!((d.crossing(1, (799, p.1)).unwrap() - 5005).abs() < 10);
    }
}
