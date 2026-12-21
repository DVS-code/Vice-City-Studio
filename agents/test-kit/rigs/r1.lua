log("rig waits for the game")
game.ready()
t0 = os.clock()
function at() return string.format("%6.1f", os.clock() - t0) end
function try(what, f, ...)
  local r = table.pack(pcall(f, ...))
  log(at(), what, table.unpack(r, 1, r.n))
  return table.unpack(r, 2, r.n)
end
try("noon", game.time, HOUR or 14, 0)
try("freeze", game.freeze_time, true)
try("invincible", player.invincible, true)
try("weather", game.weather, "SUNNY")
try("traffic", game.traffic, 0)
wait(3000)
-- the game starts with him in a car: out of its way
X, Y, Z = player.position()
H = player.heading()
local r = math.rad(H)
FX, FY = -math.sin(r), math.cos(r)
log(at(), "player at", X, Y, Z, "heading", H, "in", player.vehicle())
function place(name, ahead, side, turn)
  local car
  for i = 1, 20 do
    car = try("spawn " .. name, vehicle.spawn, name)
    if car then break end
    wait(1500)
  end
  wait(1000)
  local px, py = X + FX * ahead + FY * side, Y + FY * ahead - FX * side
  try("move", entity.move, car, px, py, Z + 0.3)
  try("turn", entity.turn, car, H + (turn or 90))
  wait(2000)
  local cx, cy, cz = entity.position(car)
  return { car = car, x = cx, y = cy, z = cz, h = math.rad(H + (turn or 90)) }
end
-- angle a round the car (0 its front, 90 its left), distance d, height e, looking at height l; off: metres towards its front; side: to its left
function view(c, name, a, d, e, l, fov, ms, off, side)
  local b = c.h + math.rad(a)
  local vx, vy = -math.sin(b), math.cos(b)
  local fx, fy = -math.sin(c.h), math.cos(c.h)
  local ox, oy = fx * (off or 0) - fy * (side or 0), fy * (off or 0) + fx * (side or 0)
  pcall(camera.look, c.x + ox + vx * d, c.y + oy + vy * d, c.z + e, c.x + ox, c.y + oy, c.z + (l or 0.4), fov or 45)
  log(at(), "view", name)
  wait(ms or 2500)
end
local c = place("zion2", 3, -16)
try("dirt is", vehicle.dirt, c.car)
view(c, "clean side", 70, 4.6, 1.1, 0.4)
try("dirt", vehicle.dirt, c.car, 1.0)
view(c, "dirty side", 70, 4.6, 1.1, 0.4, 45, 3500)
view(c, "dirty front", 25, 4.6, 1.4, 0.4)
view(c, "dirty rear", 150, 4.6, 1.4, 0.4)
view(c, "dirty top", 60, 3.4, 3.0, 0.4)
-- inside: from between the seats to the front, and from the dash to the back
local function inside(name, fx, fs, fh, tx, ts, th, fov, ms)
  local ux, uy = -math.sin(c.h), math.cos(c.h)
  local function p(f, s, u) return c.x + ux * f - uy * s, c.y + uy * f + ux * s, c.z + u end
  local a1, a2, a3 = p(fx, fs, fh)
  local b1, b2, b3 = p(tx, ts, th)
  pcall(camera.look, a1, a2, a3, b1, b2, b3, fov or 60)
  log(at(), "inside", name)
  wait(ms or 2500)
end
inside("dash", -0.45, 0.0, 0.75, 0.6, 0.15, 0.45, 70)
inside("wheel", -0.35, 0.38, 0.78, 0.5, 0.38, 0.45, 70)
inside("seats", 0.35, 0.0, 0.75, -0.8, 0.0, 0.35, 70)
try("clean", vehicle.dirt, c.car, 0.0)
camera.off()
-- beside the driver's door first
local b = c.h + math.rad(90)
try("to the car", player.teleport, c.x - math.sin(b) * 3.0, c.y + math.cos(b) * 3.0, c.z + 0.3)
wait(1500)
try("walk in", player.walk_in, c.car)
for i = 1, 24 do
  view(c, "getting in", 70, 3.6, 1.3, 0.5, 50, 400)
  if i > 8 and player.vehicle() then break end
end
log(at(), "in", player.vehicle())
if not player.vehicle() then try("enter", player.enter, c.car) wait(1500) end
try("night", game.time, 22, 0)
wait(1500)
try("lights", vehicle.lights, c.car, true, false)
log("STEP night " .. at())
local n = 0
while true do
  local x, y, z = entity.position(c.car)
  c.x, c.y, c.z = x, y, z
  view(c, "rear", 170, 4.4, 1.2, 0.5, 45, 500)
end
