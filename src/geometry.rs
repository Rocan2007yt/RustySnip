//! Geometría del escritorio virtual.
//!
//! Regla central de RustySnip (spec §4.5): **todas las coordenadas de captura
//! son píxeles físicos**. Los puntos lógicos (los que usa egui, en puntos
//! independientemente del DPI) solo existen dentro de un viewport; se
//! convierten a físicos en este módulo y en ningún otro sitio.
//!
//! Un monitor secundario a la izquierda del primario tiene `x` negativa y
//! uno encima tiene `y` negativa: los tipos son `i32` con signo a propósito.

/// Punto en píxeles físicos del escritorio virtual (puede ser negativo).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PhysicalPoint {
    pub x: i32,
    pub y: i32,
}

impl PhysicalPoint {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// Rectángulo en píxeles físicos. `x`/`y` pueden ser negativos (monitores
/// secundarios a la izquierda/encima del primario).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PhysicalRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl PhysicalRect {
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Borde derecho (exclusivo), con saturación para no desbordar.
    pub fn right(&self) -> i32 {
        self.x.saturating_add(self.width as i32)
    }

    /// Borde inferior (exclusivo), con saturación para no desbordar.
    pub fn bottom(&self) -> i32 {
        self.y.saturating_add(self.height as i32)
    }

    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    pub fn contains(&self, p: PhysicalPoint) -> bool {
        p.x >= self.x && p.x < self.right() && p.y >= self.y && p.y < self.bottom()
    }

    /// Intersección con otro rectángulo; `None` si no se solapan.
    pub fn intersection(&self, other: &PhysicalRect) -> Option<PhysicalRect> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        if right <= x || bottom <= y {
            return None;
        }
        Some(Self::new(x, y, (right - x) as u32, (bottom - y) as u32))
    }

    /// Rectángulo envolvente mínimo que contiene a ambos.
    pub fn union(&self, other: &PhysicalRect) -> PhysicalRect {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let right = self.right().max(other.right());
        let bottom = self.bottom().max(other.bottom());
        Self::new(x, y, (right - x).max(0) as u32, (bottom - y).max(0) as u32)
    }
}

/// Rectángulo definido por dos esquinas cualesquiera (el arrastre puede ir
/// en cualquier dirección), siempre normalizado (ancho/alto >= 0).
pub fn rect_from_points(a: PhysicalPoint, b: PhysicalPoint) -> PhysicalRect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    PhysicalRect::new(x, y, (a.x - b.x).unsigned_abs(), (a.y - b.y).unsigned_abs())
}

/// Punto en puntos lógicos de egui (independiente del DPI), relativo al
/// viewport/monitor donde se mide.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LogicalPoint {
    pub x: f32,
    pub y: f32,
}

impl LogicalPoint {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// Rectángulo en puntos lógicos, con origen en la esquina superior izquierda
/// del viewport que lo contiene.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LogicalRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl LogicalRect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }
}

/// Información de un monitor en píxeles físicos.
#[derive(Clone, Debug, PartialEq)]
pub struct MonitorInfo {
    /// Identificador estable dentro de la sesión (nombre de dispositivo si se conoce).
    pub id: String,
    pub name: String,
    /// Límites en píxeles físicos del escritorio virtual (x/y pueden ser negativos).
    pub bounds: PhysicalRect,
    /// Factor de escalado DPI: 1.0 = 100 %, 1.5 = 150 %…
    pub scale_factor: f32,
    pub is_primary: bool,
}

impl MonitorInfo {
    fn scale(&self) -> f32 {
        if self.scale_factor.is_finite() && self.scale_factor > 0.0 {
            self.scale_factor
        } else {
            1.0
        }
    }

    /// Límites del monitor en puntos lógicos (origen en el origen del
    /// escritorio virtual lógico). Es la estimación que usa winit/egui para
    /// colocar las ventanas sobre este monitor.
    pub fn logical_bounds(&self) -> LogicalRect {
        let s = self.scale();
        LogicalRect::new(
            self.bounds.x as f32 / s,
            self.bounds.y as f32 / s,
            self.bounds.width as f32 / s,
            self.bounds.height as f32 / s,
        )
    }

    /// Convierte un punto lógico **local** (0,0 = esquina del monitor) a
    /// píxeles físicos globales del escritorio virtual.
    pub fn physical_point_from_local(&self, local: LogicalPoint) -> PhysicalPoint {
        let s = self.scale();
        PhysicalPoint::new(
            self.bounds.x.saturating_add((local.x * s).round() as i32),
            self.bounds.y.saturating_add((local.y * s).round() as i32),
        )
    }

    /// Convierte un punto físico global a puntos lógicos locales al monitor.
    pub fn local_from_physical(&self, global: PhysicalPoint) -> LogicalPoint {
        let s = self.scale();
        LogicalPoint::new(
            (global.x - self.bounds.x) as f32 / s,
            (global.y - self.bounds.y) as f32 / s,
        )
    }

    /// Rectángulo físico global definido por dos puntos lógicos locales.
    pub fn physical_rect_from_local_points(
        &self,
        a: LogicalPoint,
        b: LogicalPoint,
    ) -> PhysicalRect {
        rect_from_points(
            self.physical_point_from_local(a),
            self.physical_point_from_local(b),
        )
    }

    /// Parte de un rectángulo físico global expresada en puntos lógicos
    /// locales a este monitor (recortada al monitor). `None` si no se tocan.
    pub fn local_rect_from_physical(&self, rect: &PhysicalRect) -> Option<LogicalRect> {
        let visible = rect.intersection(&self.bounds)?;
        let s = self.scale();
        Some(LogicalRect::new(
            (visible.x - self.bounds.x) as f32 / s,
            (visible.y - self.bounds.y) as f32 / s,
            visible.width as f32 / s,
            visible.height as f32 / s,
        ))
    }
}

/// Convierte una longitud lógica a píxeles físicos para un factor dado.
pub fn logical_length_to_physical(value: f32, scale_factor: f32) -> u32 {
    let s = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    (value.max(0.0) * s).round() as u32
}
