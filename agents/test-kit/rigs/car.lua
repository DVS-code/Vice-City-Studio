CAR = CAR or "zion2"
local function inside(c, name, fx, fs, fh, tx, ts, th, fov, ms)
  local ux, uy = -math.sin(c.h), math.cos(c.h)
  local function p(f, s, u) return c.x + ux * f - uy * s, c.y + uy * f + ux * s, c.z + u end
  local a1, a2, a3 = p(fx, fs, fh)
  local b1, b2, b3 = p(tx, ts, th)
  pcall(camera.look, a1, a2, a3, b1, b2, b3, fov or 60)
  log(at(), "inside", name)
  wait(ms or 2500)
end
local c = place(CAR, 3, -16)
local s = STOCK and place(STOCK, 9, -16)
view(c, "side", 70, 4.6, 1.1, 0.4)
view(c, "rear day", 150, 4.6, 1.4, 0.4)
inside(c, "dash", -0.45, 0.0, 0.75, 0.6, 0.15, 0.45, 70)
inside(c, "seats", 0.35, 0.0, 0.75, -0.8, 0.0, 0.35, 70)
if s then inside(s, "stock dash", -0.45, 0.0, 0.75, 0.6, 0.15, 0.45, 70) end
try("night", game.time, 22, 0)
try("enter", player.enter, c.car)
wait(1500)
for _, v in ipairs({ c, s or c }) do
  try("engine", vehicle.engine, v.car, true)
  try("lights", vehicle.lights, v.car, true, false)
end
view(c, "front lit", 20, 5.0, 1.3, 0.5, 45, 2500)
view(c, "rear lit", 165, 5.0, 1.3, 0.5, 45, 2500)
if s then view(s, "stock front lit", 20, 5.0, 1.3, 0.5, 45, 2000) view(s, "stock rear lit", 165, 5.0, 1.3, 0.5, 45, 2000) end
log("STEP night " .. at())
if EXTRA then EXTRA(c, s, inside) end
while true do
  local x, y, z = entity.position(c.car)
  c.x, c.y, c.z = x, y, z
  c.h = math.rad(entity.heading(c.car))
  view(c, "rear", 165, 5.0, 1.3, 0.5, 45, 250)
end
