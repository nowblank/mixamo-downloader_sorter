//! The moving previews. They are read in the background and made small, and only the ones that were on screen lately
//! are kept, so that a library of thousands doesn't fill the memory.

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions, Ui, vec2};
use image::{AnimationDecoder, ImageDecoder};
use image::codecs::gif::GifDecoder;
use image::imageops::{FilterType, resize};
use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

const KEPT: usize = 48;
const MOST_FRAMES: usize = 48;
const READERS: usize = 2;
/// Rows that were scrolled past while reading aren't worth it any more.
const LONGEST_QUEUE: usize = 24;

type Key = (PathBuf, u32);

struct Movie {
    frames: Vec<(Arc<ColorImage>, f64)>,
    length: f64,
}

struct Shown {
    movie: Movie,
    texture: TextureHandle,
    at: usize,
}

enum Slot {
    Reading,
    Ready(Shown),
    Broken,
}

pub struct Previews {
    slots: HashMap<Key, (Slot, u64)>,
    queue: Arc<(Mutex<Vec<Key>>, Condvar)>,
    done: Receiver<(Key, Option<Movie>)>,
    tick: u64,
}

fn read(file: &Path, side: u32) -> Option<Movie> {
    let mut decoder = GifDecoder::new(BufReader::new(File::open(file).ok()?)).ok()?;
    // A damaged file can claim to be enormous. Mixamo's own are a few hundred pixels wide.
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(2048), Some(2048));
    decoder.set_limits(limits).ok()?;
    let (mut frames, mut length) = (vec![], 0.0);
    let all: Vec<_> = decoder.into_frames().map_while(Result::ok).take(400).collect();
    // A long one is shown with fewer pictures, at the same speed.
    let step = all.len().div_ceil(MOST_FRAMES).max(1);
    for some in all.chunks(step) {
        let time: f64 = some.iter().map(|f| Duration::from(f.delay()).as_secs_f64().max(0.02)).sum();
        let picture = some[0].buffer();
        let scale = f64::from(side) / f64::from(picture.width().max(picture.height()).max(1));
        let small = |n: u32| ((f64::from(n) * scale).round() as u32).max(1);
        let picture = resize(picture, small(picture.width()), small(picture.height()), FilterType::Triangle);
        let size = [picture.width() as usize, picture.height() as usize];
        frames.push((Arc::new(ColorImage::from_rgba_unmultiplied(size, picture.as_raw())), time));
        length += time;
    }
    (!frames.is_empty()).then_some(Movie { frames, length })
}

impl Previews {
    pub fn new(ctx: &egui::Context) -> Previews {
        let queue: Arc<(Mutex<Vec<Key>>, Condvar)> = Arc::default();
        let (send, done): (Sender<(Key, Option<Movie>)>, _) = channel();
        for _ in 0..READERS {
            let (queue, send, ctx) = (queue.clone(), send.clone(), ctx.clone());
            std::thread::spawn(move || {
                loop {
                    let mut list = queue.0.lock().unwrap();
                    // The newest first: that is what is on screen now.
                    let key = loop {
                        match list.pop() {
                            Some(k) => break k,
                            None => list = queue.1.wait(list).unwrap(),
                        }
                    };
                    drop(list);
                    let movie = std::panic::catch_unwind(|| read(&key.0, key.1)).ok().flatten();
                    if send.send((key, movie)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Previews { slots: HashMap::new(), queue, done, tick: 0 }
    }

    /// Forgets everything, because files may have changed.
    pub fn clear(&mut self) {
        self.queue.0.lock().unwrap().clear();
        self.slots.clear();
    }

    /// Call once for every picture of the window.
    pub fn catch_up(&mut self, ctx: &egui::Context) {
        self.tick += 1;
        while let Ok((key, movie)) = self.done.try_recv() {
            let Some(slot) = self.slots.get_mut(&key) else { continue };
            slot.0 = match movie {
                Some(movie) => {
                    let texture = ctx.load_texture("preview", movie.frames[0].0.clone(), TextureOptions::LINEAR);
                    Slot::Ready(Shown { movie, texture, at: 0 })
                }
                None => Slot::Broken,
            };
        }
        while self.slots.len() > KEPT {
            let oldest = self.slots.iter().filter(|(_, (_, used))| used + 1 < self.tick).min_by_key(|(_, (_, used))| *used).map(|(k, _)| k.clone());
            let Some(k) = oldest else { break };
            self.slots.remove(&k);
        }
    }

    pub fn idle(&self) -> bool {
        !self.slots.values().any(|(s, _)| matches!(s, Slot::Reading))
    }

    /// Draws a preview in a square of this size. It only moves while the window is in front.
    pub fn show(&mut self, ui: &mut Ui, file: &Path, side: f32) {
        let (rect, _) = ui.allocate_exact_size(vec2(side, side), egui::Sense::hover());
        ui.painter().rect_filled(rect, 4.0, crate::look::BACK);
        let pixels = ((side * ui.pixels_per_point()).ceil() as u32).next_multiple_of(16).min(320);
        let key = (file.to_path_buf(), pixels);
        let (slot, used) = self.slots.entry(key.clone()).or_insert_with(|| {
            let mut list = self.queue.0.lock().unwrap();
            list.push(key);
            self.queue.1.notify_one();
            (Slot::Reading, 0)
        });
        *used = self.tick;
        match slot {
            Slot::Ready(s) => {
                let (time, moving) = ui.input(|i| (i.time, i.focused));
                if moving && s.movie.frames.len() > 1 {
                    let (mut left, mut at) = (time % s.movie.length, 0);
                    while at + 1 < s.movie.frames.len() && left >= s.movie.frames[at].1 {
                        left -= s.movie.frames[at].1;
                        at += 1;
                    }
                    if at != s.at {
                        s.at = at;
                        s.texture.set(s.movie.frames[at].0.clone(), TextureOptions::LINEAR);
                    }
                    ui.ctx().request_repaint_after(Duration::from_secs_f64((s.movie.frames[at].1 - left).clamp(0.02, 1.0)));
                }
                let size = s.texture.resolution_vec2();
                let size = size * (side / size.max_elem());
                let place = egui::Rect::from_center_size(rect.center(), size);
                ui.painter().add(egui::epaint::RectShape::filled(place, 4.0, egui::Color32::WHITE).with_texture(s.texture.id(), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0))));
            }
            Slot::Broken => {
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "no GIF", egui::FontId::proportional(11.0), crate::look::SOFT);
            }
            Slot::Reading => {}
        }
        // Forget the rows that were only passed by.
        let mut list = self.queue.0.lock().unwrap();
        while list.len() > LONGEST_QUEUE {
            let k = list.remove(0);
            self.slots.remove(&k);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_moving_preview_and_makes_it_small() {
        let dir = tempfile::tempdir().unwrap();
        let (good, bad) = (dir.path().join("a.gif"), dir.path().join("b.gif"));
        std::fs::write(&good, mds_testing::gif("x")).unwrap();
        std::fs::write(&bad, b"GIF89a and then nonsense").unwrap();
        let m = read(&good, 32).unwrap();
        assert_eq!((m.frames.len(), m.frames[0].0.resolution()), (12, [32, 32]));
        assert!(m.frames[0].0.pixels() != m.frames[5].0.pixels(), "it moves");
        assert!(read(&bad, 32).is_none());
    }
}
