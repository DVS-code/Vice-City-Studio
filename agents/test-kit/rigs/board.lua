-- the board of surfaces on a few zion2s, each with the trim it happens to get
for k = 1, N or 3 do
  local c = place("zion2", 3, -16, TURN)
  view(c, "board" .. k, 90, 5.2, 2.7, 2.7, 45, 3500)
  local ux, uy = -math.sin(c.h), math.cos(c.h)
  local function p(f, s, u) return c.x + ux * f - uy * s, c.y + uy * f + ux * s, c.z + u end
  local a1, a2, a3 = p(0.35, 0, 0.75); local b1, b2, b3 = p(-0.8, 0, 0.35)
  pcall(camera.look, a1, a2, a3, b1, b2, b3, 70); log(at(), "inside", "seats" .. k); wait(2500)
  try("away", entity.move, c.car, X + FX * 60, Y + FY * (60 + 8 * k), Z + 1)
end
log("RIG DONE")
wait(5000)
