use crate::{
    catalog::Entry,
    model::{Geometry, Model},
};
use glam::{Quat, Vec3};

const METAL: u32 = 0x778797;
const STEEL: u32 = 0xa9b8b9;
const DARK: u32 = 0x293337;
const GLASS: u32 = 0x66afd0;
const ORANGE: u32 = 0xef9a52;
const COPPER: u32 = 0xba662e;

pub struct Builder<'a> {
    entry: &'a Entry,
    meshes: Vec<Geometry>,
}

impl<'a> Builder<'a> {
    pub fn new(entry: &'a Entry) -> Self {
        Self {
            entry,
            meshes: Vec::new(),
        }
    }

    pub fn finish(self) -> Result<Model, String> {
        Model::from_geometry(self.meshes, self.entry)
    }

    pub fn mesh(
        &mut self,
        part: &str,
        color: u32,
        alpha: f32,
        vertices: Vec<Vec3>,
        indices: Vec<u32>,
    ) {
        let rgb = [(color >> 16) as u8, (color >> 8) as u8, color as u8];
        let [r, g, b] = rgb.map(|value| (f32::from(value) / 255.0).powf(2.2));
        let part = self.entry.parts.iter().position(|item| item.id == part);
        self.meshes
            .push(Geometry::new(vertices, indices, [r, g, b, alpha], part));
    }

    pub fn cuboid(&mut self, part: &str, color: u32, center: Vec3, size: Vec3) {
        let mut vertices = Vec::with_capacity(24);
        let mut indices = Vec::with_capacity(36);
        for [axis, horizontal, vertical] in [
            [Vec3::X, Vec3::Y, Vec3::Z],
            [-Vec3::X, -Vec3::Y, Vec3::Z],
            [Vec3::Y, Vec3::Z, Vec3::X],
            [-Vec3::Y, -Vec3::Z, Vec3::X],
            [Vec3::Z, Vec3::X, Vec3::Y],
            [-Vec3::Z, -Vec3::X, Vec3::Y],
        ] {
            let start = vertices.len() as u32;
            for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                vertices.push(center + (axis + a * horizontal + b * vertical) * size * 0.5);
            }
            indices.extend([start, start + 1, start + 2, start, start + 2, start + 3]);
        }
        self.mesh(part, color, 1.0, vertices, indices);
    }

    pub fn lathe(
        &mut self,
        part: &str,
        color: u32,
        ends: [Vec3; 2],
        profile: &[(f32, f32)],
        alpha: f32,
    ) {
        let direction = ends[1] - ends[0];
        if direction.length_squared() < 1e-8 {
            return;
        }
        let rotation = Quat::from_rotation_arc(Vec3::Y, direction.normalize());
        let length = direction.length();
        let mut points = Vec::new();
        let mut triangles = Vec::new();
        const SIDES: u32 = 36;
        for &(radius, height) in profile {
            for side in 0..SIDES {
                let theta = side as f32 * std::f32::consts::TAU / SIDES as f32;
                points.push(
                    ends[0]
                        + rotation
                            * Vec3::new(
                                radius * theta.cos(),
                                height * length,
                                radius * theta.sin(),
                            ),
                );
            }
        }
        for row in 0..profile.len().saturating_sub(1) as u32 {
            for side in 0..SIDES {
                let a = row * SIDES + side;
                let b = row * SIDES + (side + 1) % SIDES;
                triangles.extend([a, a + SIDES, b, b, a + SIDES, b + SIDES]);
            }
        }
        self.mesh(part, color, alpha, points, triangles);
    }

    pub fn cylinder(&mut self, part: &str, color: u32, from: Vec3, to: Vec3, radius: f32) {
        self.lathe(
            part,
            color,
            [from, to],
            &[(0.0, 0.0), (radius, 0.0), (radius, 1.0), (0.0, 1.0)],
            1.0,
        );
    }

    pub fn ring(
        &mut self,
        part: &str,
        color: u32,
        center: Vec3,
        axis: Vec3,
        radius: f32,
        thickness: f32,
    ) {
        let profile = (0..=12)
            .map(|step| {
                let angle = step as f32 * std::f32::consts::TAU / 12.0;
                (radius + thickness * angle.cos(), 0.5 + 0.5 * angle.sin())
            })
            .collect::<Vec<_>>();
        self.lathe(
            part,
            color,
            [center - axis * thickness, center + axis * thickness],
            &profile,
            1.0,
        );
    }

    pub fn sphere(&mut self, part: &str, color: u32, center: Vec3, radius: f32) {
        let profile = (0..=14)
            .map(|step| {
                let angle = step as f32 * std::f32::consts::PI / 14.0;
                (radius * angle.sin(), (1.0 - angle.cos()) * 0.5)
            })
            .collect::<Vec<_>>();
        self.lathe(
            part,
            color,
            [center - Vec3::Y * radius, center + Vec3::Y * radius],
            &profile,
            1.0,
        );
    }

    pub fn link(&mut self, part: &str, color: u32, path: &[Vec3], radius: f32) {
        for pair in path.windows(2) {
            self.cylinder(part, color, pair[0], pair[1], radius);
        }
    }
}

pub fn build(entry: &Entry) -> Result<Model, String> {
    let mut mesh = Builder::new(entry);
    match entry.id.as_str() {
        "black-hole" => black_hole(&mut mesh),
        "telescope" => telescope(&mut mesh),
        "electromagnet" => electromagnet(&mut mesh),
        "window-air-conditioner" => air_conditioner(&mut mesh),
        "states-of-matter" => matter(&mut mesh),
        "bicycle-hub" => hub(&mut mesh),
        "microscope" => microscope(&mut mesh),
        _ => return Err("There is no procedural scene for this entry".into()),
    }
    mesh.finish()
}

fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

fn black_hole(mesh: &mut Builder<'_>) {
    mesh.sphere("horizon", 0x080809, v(0.0, 0.5, 0.0), 0.34);
    mesh.ring("photon", 0xfacc80, v(0.0, 0.5, 0.0), Vec3::Y, 0.47, 0.017);
    mesh.ring("isco", 0xf18e44, v(0.0, 0.49, 0.0), Vec3::Y, 0.59, 0.013);
    for step in 0..16 {
        let radius = 0.68 + step as f32 * 0.037;
        let color = if step % 3 == 0 { 0xffde91 } else { 0xb64a27 };
        mesh.ring("disk", color, v(0.0, 0.5, 0.0), Vec3::Y, radius, 0.016);
    }
    let ray = (0..=48)
        .map(|step| {
            let angle = step as f32 / 48.0 * std::f32::consts::PI;
            v(0.78 * angle.cos(), 0.50 + 0.89 * angle.sin(), -0.12)
        })
        .collect::<Vec<_>>();
    mesh.link("lensed", 0xff9b51, &ray, 0.013);
    for i in -8..=8 {
        let point = |column: i32, row: i32| {
            let x = column as f32 * 0.16;
            let z = row as f32 * 0.16;
            v(x, -0.22 - 0.85 * (-3.8 * (x * x + z * z)).exp(), z)
        };
        let across = (-8..=8).map(|j| point(i, j)).collect::<Vec<_>>();
        let length = (-8..=8).map(|j| point(j, i)).collect::<Vec<_>>();
        mesh.link("funnel", 0x5876a0, &across, 0.009);
        mesh.link("funnel", 0x5876a0, &length, 0.009);
    }
    mesh.lathe(
        "star",
        0xc4e9ff,
        [v(1.12, 0.68, 0.32), v(1.63, 1.05, 0.48)],
        &[(0.0, 0.0), (0.06, 0.35), (0.11, 0.70), (0.0, 1.0)],
        1.0,
    );
    mesh.link(
        "stream",
        0x85b9ed,
        &[v(0.67, 0.5, 0.25), v(0.91, 0.53, 0.39), v(1.19, 0.73, 0.33)],
        0.034,
    );
    for i in 0..4 {
        mesh.sphere("scale", STEEL, v(i as f32 * 0.24, -0.32, 1.35), 0.026);
    }
}

fn telescope(mesh: &mut Builder<'_>) {
    for angle in [0.1_f32, 2.194, 4.289] {
        let foot = v(0.72 * angle.cos(), -1.1, 0.72 * angle.sin());
        mesh.cylinder("tripod", STEEL, v(0.0, 0.10, 0.0), foot, 0.07);
        mesh.sphere("foot", DARK, foot, 0.088);
    }
    mesh.cylinder("tray", DARK, v(0.0, -0.52, 0.0), v(0.0, -0.46, 0.0), 0.35);
    mesh.sphere("mount", METAL, v(0.0, 0.15, 0.0), 0.19);
    mesh.cylinder("knob", ORANGE, v(0.0, 0.12, 0.0), v(0.0, 0.12, 0.31), 0.059);
    let a = v(-0.64, 0.22, 0.03);
    let b = v(0.75, 0.93, 0.03);
    let direction = (b - a).normalize();
    mesh.cylinder("tube", 0xe3e4dc, a, b, 0.205);
    mesh.cylinder(
        "shield",
        0xe9e8e1,
        b - direction * 0.16,
        b + direction * 0.16,
        0.236,
    );
    mesh.cylinder(
        "objective",
        GLASS,
        b + direction * 0.162,
        b + direction * 0.178,
        0.182,
    );
    mesh.cylinder("focuser", METAL, a - direction * 0.21, a, 0.10);
    mesh.cylinder(
        "eyepiece",
        DARK,
        a - direction * 0.37,
        a - direction * 0.19,
        0.067,
    );
    for fraction in [0.34, 0.63] {
        mesh.ring("ring", DARK, a.lerp(b, fraction), direction, 0.212, 0.027);
    }
    mesh.cylinder(
        "finder",
        DARK,
        a.lerp(b, 0.36) + Vec3::Y * 0.27,
        a.lerp(b, 0.73) + Vec3::Y * 0.27,
        0.058,
    );
}

fn electromagnet(mesh: &mut Builder<'_>) {
    mesh.cuboid("board", 0x8f6441, v(0.0, -0.2, 0.0), v(2.6, 0.19, 1.71));
    mesh.cuboid("holder", DARK, v(-0.79, -0.017, 0.06), v(0.57, 0.23, 0.89));
    for z in [-0.18, 0.15, 0.47] {
        mesh.cylinder(
            "battery",
            0x387a9f,
            v(-1.01, 0.16, z),
            v(-0.58, 0.16, z),
            0.126,
        );
        mesh.cylinder(
            "battery",
            ORANGE,
            v(-0.58, 0.16, z),
            v(-0.55, 0.16, z),
            0.098,
        );
    }
    mesh.cuboid("switch", STEEL, v(-0.17, 0.0, 0.54), v(0.39, 0.14, 0.26));
    mesh.cylinder(
        "lever",
        COPPER,
        v(-0.35, 0.09, 0.54),
        v(-0.04, 0.29, 0.54),
        0.032,
    );
    for x in [0.17, 0.84] {
        mesh.cuboid("support", 0xb68a5d, v(x, 0.025, -0.32), v(0.12, 0.25, 0.36));
    }
    mesh.cylinder(
        "nail",
        STEEL,
        v(-0.02, 0.23, -0.32),
        v(1.14, 0.23, -0.32),
        0.052,
    );
    for i in 0..23 {
        mesh.ring(
            "coil",
            COPPER,
            v(0.18 + i as f32 * 0.027, 0.23, -0.32),
            Vec3::X,
            0.105,
            0.016,
        );
    }
    mesh.link(
        "wire",
        0xd54a47,
        &[
            v(-0.57, 0.21, 0.47),
            v(-0.42, 0.15, 0.52),
            v(-0.35, 0.09, 0.54),
        ],
        0.022,
    );
    mesh.link(
        "wire",
        0x465d88,
        &[
            v(-0.06, 0.12, 0.54),
            v(0.22, 0.10, 0.14),
            v(0.18, 0.23, -0.32),
        ],
        0.025,
    );
    mesh.link(
        "clip",
        STEEL,
        &[
            v(0.83, -0.05, -0.57),
            v(1.02, -0.05, -0.68),
            v(1.13, -0.05, -0.59),
            v(0.96, -0.05, -0.48),
        ],
        0.023,
    );
    mesh.cylinder(
        "compass",
        DARK,
        v(0.8, -0.1, 0.43),
        v(0.8, 0.035, 0.43),
        0.255,
    );
    mesh.cylinder(
        "needle",
        0xe65d52,
        v(0.69, 0.045, 0.42),
        v(0.94, 0.045, 0.42),
        0.023,
    );
}

fn air_conditioner(mesh: &mut Builder<'_>) {
    mesh.cuboid("chassis", METAL, v(0.0, -0.49, 0.0), v(2.37, 0.15, 1.75));
    mesh.cuboid("fascia", 0xe0e7e1, v(0.0, -0.25, 0.89), v(2.34, 0.45, 0.13));
    mesh.cuboid("bulkhead", STEEL, v(0.0, -0.13, -0.05), v(2.11, 0.64, 0.05));
    for i in 0..13 {
        let x = -1.04 + i as f32 * 0.159;
        mesh.cuboid("intake", DARK, v(x, -0.32, 0.973), v(0.086, 0.12, 0.032));
        mesh.cuboid(
            "outlet",
            0x5f7374,
            v(x, -0.12, 0.977),
            v(0.115, 0.078, 0.037),
        );
        mesh.cuboid("evaporator", STEEL, v(x, -0.15, 0.52), v(0.025, 0.44, 0.22));
        mesh.cuboid(
            "condenser",
            COPPER,
            v(x, -0.11, -0.72),
            v(0.024, 0.57, 0.26),
        );
    }
    mesh.cuboid("controls", DARK, v(1.04, -0.25, 0.98), v(0.23, 0.21, 0.06));
    mesh.cylinder(
        "blower",
        DARK,
        v(-0.84, -0.16, 0.23),
        v(0.84, -0.16, 0.23),
        0.16,
    );
    mesh.cylinder(
        "drain",
        GLASS,
        v(-0.88, -0.37, 0.29),
        v(-1.18, -0.43, 0.85),
        0.036,
    );
    mesh.cylinder(
        "fan",
        DARK,
        v(-0.43, -0.14, -0.35),
        v(-0.43, -0.14, -0.13),
        0.16,
    );
    for step in 0..5 {
        let angle = step as f32 * std::f32::consts::TAU / 5.0;
        mesh.cylinder(
            "fan",
            DARK,
            v(-0.43, -0.14, -0.24),
            v(
                -0.43 + angle.cos() * 0.29,
                -0.14 + angle.sin() * 0.29,
                -0.24,
            ),
            0.043,
        );
    }
    mesh.cylinder(
        "compressor",
        0x374446,
        v(0.64, -0.39, -0.40),
        v(0.64, 0.23, -0.40),
        0.22,
    );
    mesh.link(
        "discharge",
        COPPER,
        &[
            v(0.64, 0.24, -0.38),
            v(0.78, 0.31, -0.53),
            v(0.84, 0.11, -0.69),
        ],
        0.034,
    );
    mesh.link(
        "metering",
        COPPER,
        &[
            v(-0.9, -0.15, -0.68),
            v(-1.02, -0.04, -0.26),
            v(-1.01, -0.07, 0.49),
        ],
        0.022,
    );
    mesh.link(
        "suction",
        METAL,
        &[
            v(0.65, 0.03, 0.49),
            v(0.99, 0.19, 0.17),
            v(0.86, 0.12, -0.38),
        ],
        0.040,
    );
}

fn matter(mesh: &mut Builder<'_>) {
    for (i, (part, color)) in [
        ("solid_jar", 0xc0deea),
        ("liquid_jar", 0x6fb3d0),
        ("gas_jar", 0xd7f0f0),
    ]
    .into_iter()
    .enumerate()
    {
        let x = i as f32 * 0.92 - 0.92;
        mesh.lathe(
            part,
            color,
            [v(x, -0.4, 0.0), v(x, 0.57, 0.0)],
            &[
                (0.0, 0.0),
                (0.30, 0.0),
                (0.31, 0.06),
                (0.31, 0.86),
                (0.23, 0.99),
                (0.22, 1.0),
            ],
            0.37,
        );
        mesh.cylinder("lid", STEEL, v(x, 0.55, 0.0), v(x, 0.67, 0.0), 0.255);
        let (name, particle) = [("solid", 0x9fcfde), ("liquid", 0x417fb7), ("gas", 0xc0dfb3)][i];
        for p in 0..18 {
            let j = p as f32;
            let (cx, cy, cz) = if i == 0 {
                (
                    (p % 3) as f32 * 0.15 - 0.15,
                    (p / 9) as f32 * 0.16 - 0.22,
                    ((p / 3) % 3) as f32 * 0.15 - 0.15,
                )
            } else {
                (
                    (j * 1.73).sin() * 0.19,
                    if i == 1 {
                        -0.29 + j / 88.0
                    } else {
                        -0.23 + j / 25.0
                    },
                    (j * 0.83).cos() * 0.20,
                )
            };
            mesh.sphere(
                name,
                particle,
                v(x + cx, cy, cz),
                if i == 2 { 0.037 } else { 0.061 },
            );
        }
        let label = ["solid_label", "liquid_label", "gas_label"][i];
        mesh.cuboid(label, 0xe3d5a8, v(x, -0.47, 0.28), v(0.68, 0.15, 0.32));
    }
    mesh.cylinder(
        "bond",
        STEEL,
        v(-1.07, -0.08, 0.15),
        v(-0.77, -0.08, 0.15),
        0.025,
    );
    mesh.cylinder(
        "surface",
        GLASS,
        v(0.0, -0.094, 0.0),
        v(0.0, -0.064, 0.0),
        0.26,
    );
    for (i, part) in ["melting", "freezing", "evaporation", "condensation"]
        .into_iter()
        .enumerate()
    {
        let x = (i / 2) as f32 * 0.91 - 0.46;
        let y = if i % 2 == 0 { 0.31 } else { 0.07 };
        mesh.cylinder(
            part,
            if i % 2 == 0 { ORANGE } else { GLASS },
            v(x - 0.12, y, 0.29),
            v(x + 0.12, y, 0.29),
            0.026,
        );
    }
}

fn hub(mesh: &mut Builder<'_>) {
    mesh.cylinder("axle", STEEL, v(-1.31, 0.0, 0.0), v(1.31, 0.0, 0.0), 0.11);
    mesh.lathe(
        "hub",
        METAL,
        [v(-0.93, 0.0, 0.0), v(0.93, 0.0, 0.0)],
        &[
            (0.22, 0.0),
            (0.31, 0.06),
            (0.24, 0.25),
            (0.20, 0.5),
            (0.24, 0.75),
            (0.31, 0.94),
            (0.22, 1.0),
        ],
        1.0,
    );
    for direction in [-1.0, 1.0] {
        let sign = direction as f32;
        mesh.ring(
            "flange",
            STEEL,
            v(sign * 0.73, 0.0, 0.0),
            Vec3::X,
            0.34,
            0.053,
        );
        for i in 0..9 {
            let a = i as f32 * std::f32::consts::TAU / 9.0;
            mesh.cylinder(
                "spoke",
                STEEL,
                v(sign * 0.73, a.cos() * 0.34, a.sin() * 0.34),
                v(sign * 0.93, a.cos() * 0.76, a.sin() * 0.76),
                0.018,
            );
            mesh.sphere(
                "ball",
                0xcddde0,
                v(sign * 0.94, a.cos() * 0.17, a.sin() * 0.17),
                0.037,
            );
            mesh.ring(
                "thread",
                METAL,
                v(sign * (1.02 + i as f32 * 0.027), 0.0, 0.0),
                Vec3::X,
                0.116,
                0.009,
            );
        }
        mesh.ring("cup", DARK, v(sign * 0.91, 0.0, 0.0), Vec3::X, 0.2, 0.024);
        mesh.ring(
            "cone",
            STEEL,
            v(sign * 1.01, 0.0, 0.0),
            Vec3::X,
            0.156,
            0.037,
        );
        mesh.ring(
            "grease",
            0xc59655,
            v(sign * 0.95, 0.0, 0.0),
            Vec3::X,
            0.186,
            0.009,
        );
        mesh.ring(
            "seal",
            DARK,
            v(sign * 1.03, 0.0, 0.0),
            Vec3::X,
            0.212,
            0.015,
        );
        mesh.ring(
            "washer",
            STEEL,
            v(sign * 1.07, 0.0, 0.0),
            Vec3::X,
            0.185,
            0.022,
        );
        mesh.cuboid(
            "locknut",
            METAL,
            v(sign * 1.15, 0.0, 0.0),
            v(0.11, 0.27, 0.27),
        );
        mesh.cuboid(
            "axle_nut",
            STEEL,
            v(sign * 1.25, 0.0, 0.0),
            v(0.10, 0.23, 0.23),
        );
    }
    mesh.cuboid("cut", 0xa8cad3, v(0.0, 0.13, 0.20), v(1.3, 0.08, 0.028));
}

fn microscope(mesh: &mut Builder<'_>) {
    let ivory = 0xe4dfd2;
    mesh.cuboid("base", ivory, v(0.0, -0.97, 0.06), v(1.52, 0.23, 1.27));
    mesh.cylinder(
        "lamp",
        ORANGE,
        v(0.0, -0.86, 0.18),
        v(0.0, -0.78, 0.18),
        0.19,
    );
    mesh.cuboid("switch", DARK, v(0.53, -0.91, 0.71), v(0.19, 0.10, 0.035));
    mesh.cylinder(
        "dimmer",
        DARK,
        v(0.64, -0.91, 0.18),
        v(0.79, -0.91, 0.18),
        0.078,
    );
    mesh.link(
        "arm",
        ivory,
        &[
            v(0.0, -0.86, -0.43),
            v(0.0, 0.43, -0.43),
            v(0.0, 0.62, -0.27),
            v(0.0, 0.62, 0.19),
        ],
        0.15,
    );
    mesh.cuboid("rack", METAL, v(0.0, -0.12, -0.28), v(0.32, 0.66, 0.09));
    for sign in [-1.0, 1.0] {
        mesh.cylinder(
            "coarse",
            DARK,
            v(sign * 0.17, 0.03, -0.43),
            v(sign * 0.40, 0.03, -0.43),
            0.115,
        );
        mesh.cylinder(
            "fine",
            METAL,
            v(sign * 0.39, 0.03, -0.43),
            v(sign * 0.49, 0.03, -0.43),
            0.075,
        );
    }
    mesh.cuboid("stage", DARK, v(0.0, -0.25, 0.17), v(0.93, 0.09, 0.78));
    mesh.cuboid("slide", GLASS, v(0.0, -0.19, 0.17), v(0.59, 0.026, 0.17));
    mesh.cuboid("clip", STEEL, v(-0.27, -0.18, 0.20), v(0.04, 0.033, 0.37));
    mesh.cylinder(
        "stageknob",
        DARK,
        v(0.42, -0.26, 0.13),
        v(0.54, -0.26, 0.13),
        0.079,
    );
    mesh.sphere("specimen", 0xe56a8e, v(0.0, -0.16, 0.17), 0.059);
    mesh.cylinder(
        "condenser",
        METAL,
        v(0.0, -0.55, 0.17),
        v(0.0, -0.32, 0.17),
        0.135,
    );
    mesh.cylinder(
        "diaphragm",
        DARK,
        v(0.0, -0.47, 0.17),
        v(-0.2, -0.47, 0.28),
        0.025,
    );
    mesh.cylinder(
        "nosepiece",
        METAL,
        v(0.0, 0.16, 0.17),
        v(0.0, 0.29, 0.17),
        0.22,
    );
    for (i, (part, color)) in [("obj4", 0xbb4737), ("obj10", 0xd5a64c), ("obj40", 0x4969aa)]
        .into_iter()
        .enumerate()
    {
        let angle = i as f32 * 2.094;
        let top = v(angle.cos() * 0.14, 0.18, 0.17 + angle.sin() * 0.136);
        let end = v(
            top.x * 1.35,
            0.03 - i as f32 * 0.03,
            0.17 + (top.z - 0.17) * 1.25,
        );
        mesh.cylinder(part, ivory, top, end, 0.064);
        mesh.ring(part, color, end, Vec3::Y, 0.059, 0.012);
    }
    mesh.cylinder("head", ivory, v(0.0, 0.28, 0.17), v(0.0, 0.68, 0.17), 0.17);
    mesh.cylinder(
        "eyepiece",
        DARK,
        v(0.0, 0.58, 0.20),
        v(0.0, 1.06, 0.47),
        0.093,
    );
    mesh.sphere("eyelens", GLASS, v(0.0, 1.07, 0.48), 0.072);
}
