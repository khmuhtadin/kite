--!strict
-- Dither fills: an 8x8 Bayer threshold over a density field (a ramp, a radial glow, a lit sphere, a sweeping band),
-- broken up by value noise. Each repaints at most `T.motion.dither_fps` (15) times a second, and only while its node
-- has `shader_clock = true` and shows; under reduced motion the engine holds its clock at 0, so every fill is still.
-- Dither is Kite's texture: the kite tail behind the load bar, the glow on the active tab, the orb, skeletons.
--
--   S.fill(props, recipe, ink)   sets `bg_shader` and `shader_params` on a node's props
--   S.recipe.orb / working / loading / skeleton / tail / glow / bar
local T = require("./tokens")

local SOURCE = [=[
// Bayer 8x8 threshold for an integer cell, in 0..1.
fn k_bayer(i: u32, j: u32) -> f32 {
    var v = 0u;
    for (var k = 0u; k < 3u; k++) {
        let a = (i >> k) & 1u;
        let b = (j >> k) & 1u;
        // The 2x2 matrix [[0, 2], [3, 1]]; lower bits weigh more.
        v += (2u * (a ^ b) + b) << (2u * (2u - k));
    }
    return (f32(v) + 0.5) / 64.0;
}
fn k_hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn k_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let a = k_hash(i);
    let b = k_hash(i + vec2<f32>(1.0, 0.0));
    let c = k_hash(i + vec2<f32>(0.0, 1.0));
    let d = k_hash(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}
fn k_fbm(p: vec2<f32>) -> f32 {
    var v = 0.0;
    var a = 0.5;
    var q = p;
    for (var i = 0; i < 4; i++) {
        v += a * k_noise(q);
        q = q * 2.03 + vec2<f32>(1.7, 9.2);
        a *= 0.5;
    }
    return v;
}
// params: [0] ink rgba
//         [1] mode, cell (points), angle (degrees), from
//         [2] to, curve, noise, scale
//         [3] seed, speed, radius, 0
// modes: 0 linear ramp, 1 radial glow, 2 lit sphere, 3 a band sweeping across (loading)
fn fill(input: FillInput) -> vec4<f32> {
    let ink = input.params[0];
    let mode = input.params[1].x;
    let cell = max(0.5, input.params[1].y);
    let lo = input.params[1].w;
    let hi = input.params[2].x;
    let curve = input.params[2].y;
    let noise = input.params[2].z;
    let scale = input.params[2].w;
    let seed = input.params[3].x;
    let speed = input.params[3].y;
    let radius = select(0.5, input.params[3].z, input.params[3].z > 0.0);
    let t = input.time * speed;

    let size = max(input.size, vec2<f32>(1.0));
    let ci = floor(input.p / cell);
    let uv = (ci + 0.5) * cell / size;
    let aspect = size.x / size.y;
    var a = radians(input.params[1].z);

    var v = 0.0;
    if mode < 0.5 {
        let r = clamp((uv.x - 0.5) * sin(a) + (uv.y - 0.5) * cos(a) + 0.5, 0.0, 1.0);
        v = lo + (hi - lo) * pow(r, curve);
    } else if mode < 1.5 {
        let d = length(vec2<f32>((uv.x - 0.5) * aspect, uv.y - 0.5)) / radius;
        let pulse = 0.08 * sin(t * 2.0);
        v = lo + (hi - lo) * pow(clamp(d + pulse, 0.0, 1.0), curve);
    } else if mode < 2.5 {
        let x = (uv.x - 0.5) * aspect / radius;
        let y = (uv.y - 0.5) / radius;
        let r2 = x * x + y * y;
        if r2 >= 1.0 {
            return vec4<f32>(0.0);
        }
        // A live sphere's light swings a little.
        a += radians(25.0) * sin(t * 1.0472);
        let l = normalize(vec3<f32>(cos(a), sin(a), 0.9));
        let lam = max(0.0, dot(vec3<f32>(x, y, sqrt(1.0 - r2)), l));
        v = 0.04 + (hi - 0.04) * pow(lam, curve);
    } else {
        let head = fract(t * 0.5) * 1.6 - 0.3;
        v = lo + hi * exp(-pow((uv.x - head) * 4.0, 2.0));
    }
    if noise > 0.0 {
        v += (k_fbm(vec2<f32>(uv.x * aspect, uv.y) * scale + vec2<f32>(seed + t, seed - t * 0.7)) - 0.5) * noise;
    }
    let lit = select(0.0, 1.0, k_bayer(u32(ci.x), u32(ci.y)) <= clamp(v, 0.0, 1.0));
    return vec4<f32>(ink.rgb, ink.a * lit);
}
]=]

local S = {}
S.dither = ui.shader(SOURCE, { fps = T.motion.dither_fps })

export type Recipe = {
	mode: number?,
	cell: number?,
	angle: number?,
	from: number?,
	to: number?,
	curve: number?,
	noise: number?,
	scale: number?,
	seed: number?,
	speed: number?,
	radius: number?,
	live: boolean?, -- moves on the shader clock
}

S.recipe = {
	orb = { mode = 2, angle = 225, to = 1, curve = 1.1 } :: Recipe,
	orb_live = { mode = 2, angle = 225, to = 1, curve = 1.1, noise = 0.3, scale = 3, speed = 0.6, live = true } :: Recipe,
	working = { mode = 1, from = 0.9, to = 0.05, curve = 1.6, noise = 0.3, scale = 3, speed = 0.8, live = true } :: Recipe,
	loading = { mode = 3, cell = 1.5, from = 0.04, to = 0.55, noise = 0.25, scale = 3, speed = 0.8, live = true } :: Recipe,
	skeleton = { mode = 0, cell = 1, angle = 90, from = 0.32, to = 0.12, curve = 0.8, noise = 0.3, scale = 3, seed = 7, speed = 0.5, live = true } :: Recipe,
	-- The kite tail: dots thin out behind the load bar's head, flickering as it flies.
	tail = { mode = 0, cell = 1, angle = 90, from = 0, to = 1, curve = 1.7, noise = 0.35, scale = 6, speed = 1.2, live = true } :: Recipe,
	-- The active tab's glow: lit at its left edge, fading out across the row. Still.
	glow = { mode = 0, cell = 1, angle = 90, from = 0.7, to = 0, curve = 0.9, noise = 0.18, scale = 5, seed = 3 } :: Recipe,
	-- The reasoning bar's fill: an even, still scatter, a little denser toward the thumb.
	bar = { mode = 0, cell = 1, angle = 90, from = 0.22, to = 0.5, noise = 0.15, scale = 6, seed = 5 } :: Recipe,
	-- The window's grain: a faint, still scatter of dots over the ground.
	grain = { mode = 0, cell = 1, from = 0.06, to = 0.06, noise = 0.5, scale = 90, seed = 11 } :: Recipe,
	-- A wide soft halo (behind the empty state's mark).
	halo = { mode = 1, cell = 1.5, from = 0.55, to = 0, curve = 0.8, noise = 0.25, scale = 3, speed = 0.4, radius = 0.5, live = true } :: Recipe,
}

-- "#rrggbb" or "#rrggbbaa" as a shader colour.
function S.rgba(hex: string, alpha: number?): { number }
	local h = string.gsub(hex, "#", "")
	local function byte(i: number): number
		return (tonumber(string.sub(h, i, i + 1), 16) :: number) / 255
	end
	return { byte(1), byte(3), byte(5), alpha or (if #h >= 8 then byte(7) else 1) }
end

-- Fill `props` with the dither at `recipe`, inked `ink` (a hex colour), at `alpha`.
function S.fill(props: { [string]: any }, recipe: Recipe, ink: string, alpha: number?): { [string]: any }
	local r = recipe
	if not T.fx.dither then
		return props
	end
	props.bg_shader = S.dither
	props.shader_params = {
		S.rgba(ink, alpha),
		{ r.mode or 0, r.cell or 1, r.angle or 0, r.from or 0 },
		{ r.to or 1, r.curve or 1, r.noise or 0, r.scale or 4 },
		{ r.seed or 0, r.speed or 0, r.radius or 0, 0 },
	}
	props.shader_clock = r.live == true
	return props
end

return S
