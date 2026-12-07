--!strict
-- Soft fills: a smooth ramp, a radial glow or a band sweeping across, in one ink. A moving one repaints at most
-- `T.motion.fill_fps` (15) times a second, and only while its node has `shader_clock = true` and shows; under
-- reduced motion the engine holds its clock at 0, so every fill is still.
--
--   S.fill(props, recipe, ink, alpha?)   sets `bg_shader` and `shader_params` on a node's props
--   S.recipe.loading / skeleton
local T = require("./tokens")

local SOURCE = [=[
// params: [0] ink rgba
//         [1] mode, 0, angle (degrees), from
//         [2] to, curve, speed, radius
// modes: 0 linear ramp, 1 radial glow, 2 a band sweeping across (loading, skeletons)
fn fill(input: FillInput) -> vec4<f32> {
    let ink = input.params[0];
    let mode = input.params[1].x;
    let lo = input.params[1].w;
    let hi = input.params[2].x;
    let curve = input.params[2].y;
    let t = input.time * input.params[2].z;
    let radius = select(0.5, input.params[2].w, input.params[2].w > 0.0);

    let size = max(input.size, vec2<f32>(1.0));
    let uv = input.p / size;
    let aspect = size.x / size.y;
    let a = radians(input.params[1].z);

    var v = 0.0;
    if mode < 0.5 {
        let r = clamp((uv.x - 0.5) * sin(a) + (uv.y - 0.5) * cos(a) + 0.5, 0.0, 1.0);
        v = lo + (hi - lo) * pow(r, curve);
    } else if mode < 1.5 {
        let d = length(vec2<f32>((uv.x - 0.5) * aspect, uv.y - 0.5)) / radius;
        v = lo + (hi - lo) * pow(clamp(d, 0.0, 1.0), curve);
    } else {
        let head = fract(t * 0.5) * 1.6 - 0.3;
        v = lo + hi * exp(-pow((uv.x - head) * 4.0, 2.0));
    }
    return vec4<f32>(ink.rgb, ink.a * clamp(v, 0.0, 1.0));
}
]=]

local S = {}
S.soft = ui.shader(SOURCE, { fps = T.motion.fill_fps })

export type Recipe = {
	mode: number?,
	angle: number?,
	from: number?,
	to: number?,
	curve: number?,
	speed: number?,
	radius: number?,
	live: boolean?, -- moves on the shader clock
}

S.recipe = {
	-- A band sweeping across: a page loading, a skeleton line.
	loading = { mode = 2, from = 0.04, to = 0.55, speed = 0.8, live = true } :: Recipe,
	skeleton = { mode = 2, from = 0.18, to = 0.3, speed = 0.5, live = true } :: Recipe,
}

-- "#rrggbb" or "#rrggbbaa" as a shader colour.
function S.rgba(hex: string, alpha: number?): { number }
	local h = string.gsub(hex, "#", "")
	local function byte(i: number): number
		return (tonumber(string.sub(h, i, i + 1), 16) :: number) / 255
	end
	return { byte(1), byte(3), byte(5), alpha or (if #h >= 8 then byte(7) else 1) }
end

-- Fill `props` with `recipe`, inked `ink` (a hex colour), at `alpha`.
function S.fill(props: { [string]: any }, recipe: Recipe, ink: string, alpha: number?): { [string]: any }
	local r = recipe
	props.bg_shader = S.soft
	props.shader_params = {
		S.rgba(ink, alpha),
		{ r.mode or 0, 0, r.angle or 0, r.from or 0 },
		{ r.to or 1, r.curve or 1, r.speed or 0, r.radius or 0 },
		{ 0, 0, 0, 0 },
	}
	props.shader_clock = r.live == true
	return props
end

return S
