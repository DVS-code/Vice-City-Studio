-- A converted car checked in the game: CAR (the donor's name) beside STOCK (a stock car) by day for their shadows, its
-- cabin and steering wheel, from 30 and 70 metres (is it drawn in full?), its lamps at night, and its doors, hood and trunk open.
-- The player is held near the lot: the save takes them back to its own spot about 10 s in, and the world streams around them.
CAR = CAR or "zion2"
STOCK = STOCK or "comet7"
local function hold()
  local x, y = player.position()
  if math.abs(x - X) + math.abs(y - Y) > 40 then
    local car = select(2, pcall(player.vehicle))
    if car then pcall(entity.move, car, X + 25, Y - 20, Z) else pcall(player.teleport, X + 25, Y - 20, Z) end
  end
end
for i = 1, 12 do hold() wait(1000) end
log(at(), "player", player.position())
local c = place(CAR, 3, -16)
local s = place(STOCK, 3, -10)
log(at(), "car origin above the ground", c.z - (Z - 0.95))
local function look(name, a, d, e, l, fov, ms) hold() view(c, name, a, d, e, l, fov, ms) end
local function inside(name, fx, fs, fh, tx, ts, th, fov)
  local ux, uy = -math.sin(c.h), math.cos(c.h)
  -- heights from the ground under the player (he stands about 0.95 m above it), not the car's origin
  local function p(f, sd, u) return c.x + ux * f - uy * sd, c.y + uy * f + ux * sd, Z - 0.95 + u end
  local a1, a2, a3 = p(fx, fs, fh)
  local b1, b2, b3 = p(tx, ts, th)
  hold()
  pcall(camera.look, a1, a2, a3, b1, b2, b3, fov or 60)
  log(at(), "view", name)
  wait(2500)
end
look("pair front", 30, 12, 3.5, 0.3, 50, 3500)
look("pair above", 90, 9, 9, 0, 55, 3000)
look("front", 25, 5.2, 1.2, 0.4)
look("side", 90, 5.5, 1.0, 0.4)
look("rear", 155, 5.2, 1.3, 0.4)
look("wheel", 60, 2.4, 0.4, 0.2, 45)
inside("dash", -0.45, 0.0, 1.15, 0.6, 0.15, 0.85, 70)
inside("wheel close", -0.2, 0.37, 1.12, 0.5, 0.37, 0.95, 55)
inside("seats", 0.35, 0.0, 1.15, -0.8, 0.0, 0.75, 70)
look("far 30", 90, 30, 4, 0.5, 14)
look("far 70", 90, 70, 14, 0.5, 6)
try("night", game.time, 22, 0)
for _, v in ipairs({ c, s }) do
  try("engine", vehicle.engine, v.car, true)
  try("lights", vehicle.lights, v.car, true, false)
end
wait(1500)
look("front lit", 20, 5.0, 1.3, 0.5, 45)
look("rear lit", 165, 5.0, 1.3, 0.5, 45)
look("side lit", 90, 6.0, 1.3, 0.5, 45)
try("day", game.time, 14, 0)
for i = 0, 5 do try("door " .. i, vehicle.door, c.car, i, true) end
wait(1500)
look("open front", 35, 6, 1.6, 0.5, 50, 3000)
look("open rear", 145, 6, 1.6, 0.5, 50, 3000)
look("open side", 95, 6, 1.4, 0.5, 50, 3000)
log("RIG DONE")
wait(3000)
