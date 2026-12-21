-- the player gets into the car himself (the pad presses Y at his door), at night; then front and rear while the pad drives
local PRESSED = 0x6A8DA5B50C5DE432
local INP = { left = 0x1036A436, right = 0xC870B7ED, headlight = 0xF1301666, brake = 0x6E1F639B, gas = 0x5B9FD4E2, exit = 0xFEFAB9B4 }
try("night", game.time, HOUR or 23, 0)
local c = place(CAR, 3, -16, TURN)
local ux, uy = -math.sin(c.h), math.cos(c.h)
local function p(f, s, u) return c.x + ux * f - uy * s, c.y + uy * f + ux * s, c.z + (u or 0) end
local dx, dy, dz = p(0.2, DOOR or 1.7, 0.3)
try("to the door", player.teleport, dx, dy, dz)
local was, stop, shot, side = {}, os.clock() + (SECONDS or 60), 0, 1
log("STEP door " .. at())
if ENTER then wait(1500) try("enter", player.enter, c.car) end
local inside = false
while os.clock() < stop do
  for n, h in pairs(INP) do
    local ok, r = pcall(native, PRESSED, 0, h)
    local on = ok and (r % 256) ~= 0
    if on ~= (was[n] or false) then was[n] = on; log(at(), "input", n, on and "down" or "up") end
  end
  local ok, car = pcall(player.vehicle)
  local now = ok and car and true or false
  if now ~= inside then inside = now; log(at(), "seated", tostring(now)) end
  if os.clock() > (said or 0) and inside then
    said = os.clock() + 1
    local ok, on = pcall(native, 0xD33613CFE552CF8A, c.car)
    log(at(), "state", "engine " .. tostring(ok and on % 256), string.format("speed %.1f", vehicle.speed(c.car)), "recipe " .. tostring(vehicle.recipe(c.car)))
  end
  if FORCE and inside and not forced then forced = true try("engine", vehicle.engine, c.car, true) try("lights", vehicle.lights, c.car, true, false) end
  if os.clock() > shot then
    shot = os.clock() + 0.08
    local x, y, z = entity.position(c.car)
    c.h = math.rad(entity.heading(c.car))
    local front = FRONT and os.clock() % 4 < 2
    local b = c.h + math.rad(inside and (front and (ANGLES or {20, 165})[1] or (ANGLES or {20, 165})[2]) or 110)
    pcall(camera.look, x - math.sin(b) * 5, y + math.cos(b) * 5, z + 1.3, x, y, z + 0.5, 45)
  end
  wait(0)
end
log("RIG DONE")
wait(3000)
