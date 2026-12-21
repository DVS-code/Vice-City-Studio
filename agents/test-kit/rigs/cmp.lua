-- the same spot, the same sun: the stock car's cabin, then the converted car's
local function inside(c, name, fx, fs, fh, tx, ts, th, fov, ms)
  local ux, uy = -math.sin(c.h), math.cos(c.h)
  local function p(f, s, u) return c.x + ux * f - uy * s, c.y + uy * f + ux * s, c.z + u end
  local a1, a2, a3 = p(fx, fs, fh)
  local b1, b2, b3 = p(tx, ts, th)
  pcall(camera.look, a1, a2, a3, b1, b2, b3, fov or 60)
  log(at(), "inside", name)
  wait(ms or 3000)
end
for _, n in ipairs(CARS) do
  local c = place(n, 3, -16, TURN)
  view(c, n .. " side", 70, 4.6, 1.1, 0.4, 45, 3000)
  inside(c, n .. " dash", -0.35, 0.0, 0.75, 0.6, 0.15, 0.45, 70)
  inside(c, n .. " seats", 0.35, 0.0, 0.75, -0.8, 0.0, 0.35, 70)
  try("away", entity.move, c.car, X + FX * 60, Y + FY * 60, Z + 1)
end
log("RIG DONE")
wait(5000)
