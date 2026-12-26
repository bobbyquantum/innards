//! What the program asks of the page: the methods of `Services` in
//! `page/services.js`.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::mpsc::Sender;

use innards_host::web::{Glyph, Kind, Page, set_page};
use js_sys::Uint8Array;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    pub type Services;
    #[wasm_bindgen(method)]
    fn part(this: &Services, data: Uint8Array);
    #[wasm_bindgen(method)]
    fn hand_over(this: &Services, name: Option<&str>);
    /// Answers with `chosen`.
    #[wasm_bindgen(method)]
    fn choose(this: &Services, song: bool);
    /// Answers with `sound_made` for each.
    #[wasm_bindgen(method)]
    fn make(this: &Services, sounds: Vec<String>);
    #[wasm_bindgen(method)]
    fn copy(this: &Services, text: &str);
    #[wasm_bindgen(method)]
    fn visit(this: &Services, url: &str);
    #[wasm_bindgen(method)]
    fn width(this: &Services, weight: &str, families: &str, text: &str) -> f32;
    #[wasm_bindgen(method)]
    fn capitals(this: &Services, weight: &str, families: &str) -> f32;
    #[wasm_bindgen(method)]
    fn draw(this: &Services, weight: &str, families: &str, text: &str, px: f32, shift: f32) -> Drawn;

    /// A drawn character, see [`Glyph`].
    type Drawn;
    #[wasm_bindgen(method, getter)]
    fn w(this: &Drawn) -> u32;
    #[wasm_bindgen(method, getter)]
    fn h(this: &Drawn) -> u32;
    #[wasm_bindgen(method, getter)]
    fn left(this: &Drawn) -> i32;
    #[wasm_bindgen(method, getter)]
    fn top(this: &Drawn) -> i32;
    #[wasm_bindgen(method, getter)]
    fn data(this: &Drawn) -> Vec<u8>;
    #[wasm_bindgen(method, getter)]
    fn picture(this: &Drawn) -> Option<web_sys::ImageBitmap>;
}

thread_local! {
    /// Who waits for a file to be chosen.
    static ASKED: RefCell<Option<Sender<Option<PathBuf>>>> = const { RefCell::new(None) };
}

pub fn serve(s: Services, command_key: bool) {
    set_page(Served(s), command_key);
}

pub fn answer(path: Option<PathBuf>) {
    if let Some(a) = ASKED.take() {
        let _ = a.send(path);
    }
}

struct Served(Services);

impl Page for Served {
    fn part(&self, data: &[u8]) {
        // A copy: browsers make no files of memory that threads share.
        self.0.part(Uint8Array::from(data));
    }

    fn hand_over(&self, name: Option<&str>) {
        self.0.hand_over(name);
    }

    fn choose(&self, kind: Kind, tell: Sender<Option<PathBuf>>) {
        ASKED.set(Some(tell));
        self.0.choose(kind != Kind::Audio);
    }

    fn make(&self, what: &[String]) {
        self.0.make(what.to_vec());
    }

    fn copy(&self, text: &str) {
        self.0.copy(text);
    }

    fn visit(&self, url: &str) {
        self.0.visit(url);
    }

    fn text_width(&self, weight: &str, families: &str, text: &str) -> f32 {
        self.0.width(weight, families, text)
    }

    fn cap_height(&self, weight: &str, families: &str) -> f32 {
        self.0.capitals(weight, families)
    }

    fn draw_text(&self, weight: &str, families: &str, text: &str, px: f32, shift: f32) -> Glyph {
        let d = self.0.draw(weight, families, text, px, shift);
        Glyph { w: d.w() as usize, h: d.h() as usize, left: d.left(), top: d.top(), data: d.data(), picture: d.picture() }
    }
}
