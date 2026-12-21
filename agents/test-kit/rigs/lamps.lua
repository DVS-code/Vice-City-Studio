-- one car at night with its engine on: front, rear, then the rear followed while the pad presses buttons; logs which game inputs they are
local PRESSED = 0x6A8DA5B50C5DE432
local INP = { left = 0x1036A436, right = 0xC870B7ED, headlight = 0xF1301666, brake = 0x6E1F639B, gas = 0x5B9FD4E2, horn = 0x63A0D258, hand = 0x65D24C98, exit = 0xFEFAB9B4 }
local c = place(CAR, 3, -16)
view(c, "rear day", 165, 4.6, 1.3, 0.5, 45, 1500)
try("night", game.time, 23, 0)
try("enter", player.enter, c.car)
wait(1200)
try("engine", vehicle.engine, c.car, true)
try("lights", vehicle.lights, c.car, true, false)
wait(800)
view(c, "front lit", 20, 5.0, 1.3, 0.5, 45, 2500)
view(c, "rear lit", 165, 5.0, 1.3, 0.5, 45, 2500)
log("STEP night " .. at())
local was, stop, shot = {}, os.clock() + (SECONDS or 45), 0
while os.clock() < stop do
  for n, h in pairs(INP) do
    local ok, r = pcall(native, PRESSED, 0, h)
    local on = ok and (r % 256) ~= 0
    if on ~= (was[n] or false) then was[n] = on; log(at(), "input", n, on and "down" or "up") end
  end
  if os.clock() > shot then
    shot = os.clock() + 0.1
    local x, y, z = entity.position(c.car)
    c.x, c.y, c.z = x, y, z
    c.h = math.rad(entity.heading(c.car))
    local b = c.h + math.rad(ANGLE or 165)
    pcall(camera.look, x - math.sin(b) * 5, y + math.cos(b) * 5, z + 1.3, x, y, z + 0.5, 45)
  end
  wait(0)
end
log("RIG DONE")
wait(3000)
