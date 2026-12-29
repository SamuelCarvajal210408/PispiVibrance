//! Niveles elegidos, la curva de color y su guardado.

use crate::display::Mode;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Game {
    pub exe: String,
    pub name: String,
    /// Ruta completa, para el ícono.
    #[serde(default)]
    pub path: String,
    pub level: u8,
    /// Resolución mientras el juego está al frente.
    #[serde(default)]
    pub mode: Option<Mode>,
    /// Ajustar la ventana del juego a esa resolución, si él no lo hace solo.
    #[serde(default)]
    pub fit: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub on: bool,
    /// Nivel para todo lo que no está en la lista de juegos.
    pub base: u8,
    pub never_change_mode: bool,
    pub games: Vec<Game>,
    /// Lo que mueve la barra: un juego, o `None` para toda la pantalla.
    #[serde(skip)]
    pub selected: Option<String>,
    #[serde(skip)]
    pub front: Front,
}

#[derive(Clone, Default, PartialEq)]
pub enum Front {
    /// La propia ventana: muestra el nivel que se está editando.
    #[default]
    Own,
    Other(String),
}

impl Default for State {
    fn default() -> Self {
        State { on: true, base: 35, never_change_mode: false, games: Vec::new(), selected: None, front: Front::Own }
    }
}

impl State {
    pub fn load(file: &Path) -> Self {
        let mut state: State = std::fs::read(file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        state.base = state.base.min(100);
        state.games.iter_mut().for_each(|g| g.level = g.level.min(100));
        state
    }

    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(file, serde_json::to_vec_pretty(self)?)
    }

    fn game(&self, exe: &str) -> Option<&Game> {
        self.games.iter().find(|g| g.exe.eq_ignore_ascii_case(exe))
    }

    fn level_of(&self, exe: Option<&str>) -> u8 {
        exe.and_then(|e| self.game(e)).map_or(self.base, |g| g.level)
    }

    /// Nivel que corresponde ver ahora.
    pub fn effective(&self) -> u8 {
        if !self.on {
            return 0;
        }
        match &self.front {
            Front::Own => self.level_of(self.selected.as_deref()),
            Front::Other(exe) => self.level_of(Some(exe)),
        }
    }

    /// Resolución que corresponde ahora, o `None` para la normal de Windows.
    /// No depende de `on`: apagar el color en plena partida no debe mover la pantalla.
    pub fn effective_mode(&self) -> Option<Mode> {
        match &self.front {
            Front::Other(exe) if !self.never_change_mode => self.game(exe)?.mode,
            _ => None,
        }
    }

    /// ¿Hay que ajustar la ventana del juego que está al frente?
    pub fn effective_fit(&self) -> bool {
        match &self.front {
            Front::Other(exe) => self.game(exe).is_some_and(|g| g.fit),
            Front::Own => false,
        }
    }

    pub fn set_fit(&mut self, exe: &str, fit: bool) {
        if let Some(game) = self.games.iter_mut().find(|g| g.exe.eq_ignore_ascii_case(exe)) {
            game.fit = fit;
        }
    }

    pub fn set_mode(&mut self, exe: &str, mode: Option<Mode>) {
        if let Some(game) = self.games.iter_mut().find(|g| g.exe.eq_ignore_ascii_case(exe)) {
            game.mode = mode;
        }
    }

    /// Al borrar una resolución, los juegos que la usaban vuelven a la de Windows.
    pub fn forget_mode(&mut self, width: u32, height: u32) {
        for game in &mut self.games {
            if game.mode.is_some_and(|m| (m.width, m.height) == (width, height)) {
                game.mode = None;
            }
        }
    }

    pub fn set_level(&mut self, level: u8) {
        let level = level.min(100);
        let selected = self.selected.clone();
        match selected.and_then(|e| self.games.iter_mut().find(|g| g.exe.eq_ignore_ascii_case(&e))) {
            Some(game) => game.level = level,
            None => self.base = level,
        }
    }

    /// Las teclas ajustan lo que está al frente, y la barra pasa a mostrarlo.
    pub fn step(&mut self, delta: i32) {
        if let Front::Other(exe) = &self.front {
            self.selected = self.game(exe).map(|g| g.exe.clone());
        }
        let level = i32::from(self.level_of(self.selected.as_deref())) + delta;
        self.on = true;
        self.set_level(level.clamp(0, 100) as u8);
    }

    pub fn add_game(&mut self, exe: String, name: String, path: String) {
        if self.game(&exe).is_none() {
            self.games.push(Game { exe: exe.clone(), name, path, level: self.base, mode: None, fit: false });
        }
        self.selected = Some(exe);
    }

    pub fn remove_game(&mut self, exe: &str) {
        self.games.retain(|g| !g.exe.eq_ignore_ascii_case(exe));
        self.selected = None;
    }
}

/// Una sola barra mueve saturación y contraste. El contraste crece mucho menos y
/// pivotea bajo el gris medio, para dar profundidad sin tapar las sombras.
/// Matriz 5x5 de Windows: vector fila [r g b a 1] por matriz.
pub fn matrix(level: u8) -> [f32; 25] {
    const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];
    const PIVOT: f32 = 0.42;
    let t = f32::from(level.min(100)) / 100.0;
    let (saturation, contrast) = (1.0 + 1.5 * t, 1.0 + 0.12 * t);
    let mut m = [0.0; 25];
    for i in 0..3 {
        for j in 0..3 {
            let own = if i == j { saturation } else { 0.0 };
            m[i * 5 + j] = contrast * (LUMA[i] * (1.0 - saturation) + own);
        }
        m[20 + i] = PIVOT * (1.0 - contrast);
    }
    m[18] = 1.0;
    m[24] = 1.0;
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(level: u8, c: [f32; 3]) -> [f32; 3] {
        let m = matrix(level);
        std::array::from_fn(|j| (0..3).map(|i| c[i] * m[i * 5 + j]).sum::<f32>() + m[20 + j])
    }

    #[test]
    fn zero_changes_nothing() {
        let c = [0.2, 0.5, 0.9];
        for (a, b) in apply(0, c).iter().zip(c) {
            assert!((a - b).abs() < 1e-5);
        }
    }

    #[test]
    fn greys_stay_neutral_and_shadows_visible() {
        for level in [35, 100] {
            for grey in [0.1, 0.5, 0.9] {
                let [r, g, b] = apply(level, [grey; 3]);
                assert!((r - g).abs() < 1e-5 && (g - b).abs() < 1e-5);
                assert!((r - grey).abs() < 0.06 && r > 0.04);
            }
        }
    }

    #[test]
    fn each_game_has_its_level() {
        let mut s = State::default();
        s.add_game("Juego.exe".into(), "Juego".into(), String::new());
        s.set_level(80);
        assert_eq!(s.effective(), 80);
        s.front = Front::Other("juego.EXE".into());
        assert_eq!(s.effective(), 80);
        s.front = Front::Other("chrome.exe".into());
        assert_eq!(s.effective(), 35);
        s.on = false;
        assert_eq!(s.effective(), 0);
    }

    #[test]
    fn keys_adjust_what_is_in_front() {
        let mut s = State::default();
        s.add_game("juego.exe".into(), "Juego".into(), String::new());
        s.front = Front::Other("otro.exe".into());
        s.step(5);
        assert_eq!((s.base, s.games[0].level), (40, 35));
        s.front = Front::Other("juego.exe".into());
        s.step(-50);
        assert_eq!((s.base, s.games[0].level), (40, 0));
    }

    #[test]
    fn resolution_only_while_the_game_is_in_front() {
        let mode = Some(Mode { width: 1440, height: 1080, hz: 144, scaling: crate::display::Scaling::Centered });
        let mut s = State::default();
        s.add_game("juego.exe".into(), "Juego".into(), String::new());
        s.set_mode("juego.exe", mode);
        assert_eq!(s.effective_mode(), None);
        s.front = Front::Other("juego.exe".into());
        s.on = false;
        assert_eq!(s.effective_mode(), mode);
        s.never_change_mode = true;
        assert_eq!(s.effective_mode(), None);
    }

    #[test]
    fn window_is_adjusted_only_for_the_game_that_asked() {
        let mut s = State::default();
        for exe in ["a.exe", "b.exe"] {
            s.add_game(exe.into(), exe.into(), String::new());
        }
        s.set_fit("a.exe", true);
        assert!(!s.effective_fit());
        s.front = Front::Other("A.exe".into());
        assert!(s.effective_fit());
        s.front = Front::Other("b.exe".into());
        assert!(!s.effective_fit());
    }

    #[test]
    fn deleted_resolution_leaves_the_other_games_alone() {
        let mode = |width| Some(Mode { width, height: 1080, hz: 144, scaling: Default::default() });
        let mut s = State::default();
        for (exe, width) in [("a.exe", 1080), ("b.exe", 1440)] {
            s.add_game(exe.into(), exe.into(), String::new());
            s.set_mode(exe, mode(width));
        }
        s.forget_mode(1080, 1080);
        assert_eq!((s.games[0].mode, s.games[1].mode), (None, mode(1440)));
    }

    #[test]
    fn removing_a_game_goes_back_to_the_screen() {
        let mut s = State::default();
        s.add_game("juego.exe".into(), "Juego".into(), String::new());
        s.remove_game("juego.exe");
        assert!(s.games.is_empty() && s.selected.is_none());
    }

    #[test]
    fn saves_and_loads() {
        let file = std::env::temp_dir().join(format!("pispi-{}.json", std::process::id()));
        let mut s = State::default();
        s.add_game("a.exe".into(), "A".into(), String::new());
        s.set_level(70);
        s.save(&file).unwrap();
        let loaded = State::load(&file);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(loaded.games, s.games);
        assert!(loaded.on && loaded.selected.is_none());
    }
}
