use std::borrow::Cow;

use gpui_kit::App;

const REGULAR: &[u8] = include_bytes!("../../assets/fonts/DejaVuSans.ttf");
const BOLD: &[u8] = include_bytes!("../../assets/fonts/DejaVuSans-Bold.ttf");
const ONEST: [&[u8]; 4] = [
    include_bytes!("../../assets/fonts/Onest-Regular.ttf"),
    include_bytes!("../../assets/fonts/Onest-Medium.ttf"),
    include_bytes!("../../assets/fonts/Onest-SemiBold.ttf"),
    include_bytes!("../../assets/fonts/Onest-Bold.ttf"),
];
const DISPLAY: [&[u8]; 2] = [
    include_bytes!("../../assets/fonts/SwoftyDisplay-Bold.ttf"),
    include_bytes!("../../assets/fonts/SwoftyDisplay-ExtraBold.ttf"),
];

pub fn install(cx: &mut App) {
    let fonts = vec![Cow::Borrowed(REGULAR), Cow::Borrowed(BOLD)];
    match cx.text_system().add_fonts(fonts) {
        Ok(()) => crate::app::app_log::step("fallback fonts installed"),
        Err(_) => crate::app::app_log::step("fallback fonts not installed"),
    }
    let own: Vec<Cow<'static, [u8]>> = ONEST.into_iter().chain(DISPLAY).map(Cow::Borrowed).collect();
    match cx.text_system().add_fonts(own) {
        Ok(()) => crate::app::app_log::step("launcher fonts installed"),
        Err(_) => crate::app::app_log::step("launcher fonts not installed"),
    }
}
