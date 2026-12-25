//! The self-test only runs on Windows; this lets the rest be type-checked
//! elsewhere.

use super::Rect;

pub fn use_real_pixels() {
    unimplemented!()
}
pub fn screen_size() -> (i32, i32) {
    unimplemented!()
}
pub fn foreground() -> isize {
    unimplemented!()
}
pub fn describe(_window: isize) -> String {
    unimplemented!()
}
pub fn text(_window: isize) -> Option<String> {
    unimplemented!()
}
pub fn set_text(_window: isize, _text: &str) -> bool {
    unimplemented!()
}
pub fn focus(_window: isize) {
    unimplemented!()
}
pub fn caret() -> Option<Rect> {
    unimplemented!()
}
pub fn in_menu() -> bool {
    unimplemented!()
}
pub fn visible_window(_title: &str) -> Option<isize> {
    unimplemented!()
}
pub fn rect(_window: isize) -> Rect {
    unimplemented!()
}
pub fn pixel(_x: i32, _y: i32) -> [u8; 3] {
    unimplemented!()
}
pub fn clipboard_sequence() -> u32 {
    unimplemented!()
}
pub fn read_clipboard() -> Result<String, String> {
    unimplemented!()
}
pub fn write_clipboard(_text: &str) -> Result<(), String> {
    unimplemented!()
}
pub const ALT: u16 = 0xa4;
pub const SHIFT: u16 = 0xa0;
pub const V: u16 = 0x56;
pub fn key(_key: u16, _down: bool) -> bool {
    unimplemented!()
}
pub fn is_down(_key: u16) -> bool {
    unimplemented!()
}
pub fn move_pointer(_x: i32, _y: i32) {
    unimplemented!()
}
pub fn click(_x: i32, _y: i32) -> bool {
    unimplemented!()
}
pub fn window_titled(_title: &str) -> Option<isize> {
    unimplemented!()
}
pub fn hold_clipboard_open(_time: std::time::Duration) -> Result<(), String> {
    unimplemented!()
}
pub fn clipboard_formats() -> Result<Vec<String>, String> {
    unimplemented!()
}
pub fn clear_clipboard() -> Result<(), String> {
    unimplemented!()
}
pub fn write_formatted(_text: &str, _html: &str) -> Result<(), String> {
    unimplemented!()
}
pub fn write_picture() -> Result<(), String> {
    unimplemented!()
}
pub fn picture_forms() -> Result<Vec<String>, String> {
    unimplemented!()
}
pub fn refuse_input(_refuse: bool) -> bool {
    unimplemented!()
}
pub fn asked() -> usize {
    unimplemented!()
}
pub fn offer_slowly(_text: &str, _by: std::time::Duration) -> Result<(), String> {
    unimplemented!()
}
