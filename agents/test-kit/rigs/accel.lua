-- the car's body up close (LOOKS), then the pad drives: forward on the right trigger, brake and reverse on the left;
-- position, heading, speed and the two pedals logged about ten times a second
local PRESSED = 0x6A8DA5B50C5DE432
local INP = { brake = 0x6E1F639B, gas = 0x5B9FD4E2 }
local c = place(CAR, 3, -16, TURN)
if LOOKS then
  view(c, "side near", 90, 3.2, 0.9, 0.5, 50, 3000)
  view(c, "side mid", 70, 6.5, 1.3, 0.5, 45, 3000)
  view(c, "roof", 95, 2.2, 2.7, 0.7, 60, 3000)
  view(c, "rear quarter", 140, 4.2, 1.3, 0.5, 45, 3000)
end
try("enter", player.enter, c.car)
wait(1500)
try("engine", vehicle.engine, c.car, true)
log(at(), "DRIVE", CAR)
local was, stop, said = {}, os.clock() + (SECONDS or 150), 0
while os.clock() < stop do
  for n, h in pairs(INP) do
    local ok, r = pcall(native, PRESSED, 0, h)
    local on = ok and (r % 256) ~= 0
    if on ~= (was[n] or false) then was[n] = on; log(at(), "input", n, on and "down" or "up") end
  end
  if os.clock() > said then
    said = os.clock() + 0.1
    local x, y, z = entity.position(c.car)
    local hd = entity.heading(c.car)
    log(at(), string.format("S %.2f %.2f %.2f %.1f %.2f", x, y, z, hd, vehicle.speed(c.car)))
    local b = math.rad(hd + 150)
    pcall(camera.look, x - math.sin(b) * 6, y + math.cos(b) * 6, z + 1.6, x, y, z + 0.5, 50)
  end
  wait(0)
end
log("RIG DONE")
wait(1500)
