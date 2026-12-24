//! Well-known binary: ISO 13249-3 with Z and M, and the flags of PostGIS.
//! Unlike [`geosource::wkb`] it keeps the numbers of any coordinate system
//! until they are turned into degrees.

use super::geometry::{BAD, Project, Result, Way, build};
use crate::model::Shape;

struct Cursor<'d> {
    data: &'d [u8],
    at: usize,
    big: bool,
    /// Vertices still allowed. What has none costs as much as one: the empty
    /// rings and parts of a file take more memory than place in it.
    left: usize,
}

impl Cursor<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        let end = self.at.checked_add(N).ok_or(BAD)?;
        let b = self.data.get(self.at..end).ok_or(BAD)?;
        self.at = end;
        b.try_into().map_err(|_| BAD)
    }

    fn int(&mut self) -> Result<u32> {
        let b = self.take()?;
        Ok(if self.big {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        })
    }

    fn number(&mut self) -> Result<f64> {
        let b = self.take()?;
        Ok(if self.big {
            f64::from_be_bytes(b)
        } else {
            f64::from_le_bytes(b)
        })
    }

    /// Type and how many numbers follow x and y.
    fn head(&mut self) -> Result<(u32, usize)> {
        self.big = match self.take::<1>()?[0] {
            0 => true,
            1 => false,
            _ => return Err(BAD),
        };
        let raw = self.int()?;
        if raw & 0x2000_0000 != 0 {
            self.int()?;
        }
        let flags = usize::from(raw & 0x8000_0000 != 0) + usize::from(raw & 0x4000_0000 != 0);
        let kind = raw & 0x0fff_ffff;
        let extra = match kind / 1000 {
            0 => 0,
            1 | 2 => 1,
            3 => 2,
            _ => return Err(BAD),
        };
        Ok((kind % 1000, flags.max(extra)))
    }

    fn position(&mut self, extra: usize) -> Result<[f64; 2]> {
        let p = [self.number()?, self.number()?];
        for _ in 0..extra {
            self.number()?;
        }
        Ok(p)
    }

    fn spend(&mut self, n: usize) -> Result<()> {
        self.left = self.left.checked_sub(n.max(1)).ok_or("too_many_vertices")?;
        Ok(())
    }

    fn line(&mut self, extra: usize) -> Result<Vec<[f64; 2]>> {
        let n = self.int()? as usize;
        self.spend(n)?;
        // The count is a claim: only what is there takes memory.
        let here = (self.data.len() - self.at) / (16 + 8 * extra);
        if n > here {
            return Err(BAD);
        }
        (0..n).map(|_| self.position(extra)).collect()
    }

    fn rings(&mut self, extra: usize) -> Result<Vec<Vec<[f64; 2]>>> {
        let n = self.int()? as usize;
        if n > (self.data.len() - self.at) / 4 {
            return Err(BAD);
        }
        if n == 0 {
            self.spend(0)?;
        }
        (0..n).map(|_| self.line(extra)).collect()
    }

    fn read(&mut self, depth: u8, out: &mut Vec<Way>) -> Result<()> {
        let (kind, extra) = self.head()?;
        match kind {
            1 => {
                self.spend(1)?;
                let p = self.position(extra)?;
                // How an empty point is written.
                if !p[0].is_nan() {
                    out.push(Way::Point(p));
                }
            }
            2 => out.push(Way::Line(self.line(extra)?)),
            3 => out.push(Way::Polygon(self.rings(extra)?)),
            4..=7 if depth < 4 => {
                let n = self.int()? as usize;
                if n > (self.data.len() - self.at) / 5 {
                    return Err(BAD);
                }
                if n == 0 {
                    self.spend(0)?;
                }
                for _ in 0..n {
                    self.read(depth + 1, out)?;
                }
            }
            // Curves and surfaces.
            _ => return Err(BAD),
        }
        Ok(())
    }
}

/// `None` for an empty geometry.
pub fn parse(data: &[u8], project: Project, max: usize) -> Result<Option<Shape>> {
    let mut c = Cursor {
        data,
        at: 0,
        big: false,
        left: max,
    };
    let mut parts = Vec::new();
    c.read(0, &mut parts)?;
    parts.retain(|p| !matches!(p, Way::Line(l) if l.is_empty()));
    parts.retain(|p| !matches!(p, Way::Polygon(r) if r.is_empty()));
    if parts.is_empty() {
        return Ok(None);
    }
    build(parts, project).map(Some)
}
