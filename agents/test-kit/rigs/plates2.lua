-- every recipe from BASE on, COUNT of them, seen from right behind at its number plate; four stand side by side so each has time to load
local function slot(i)
  local a = 3 + (SPOTS and SPOTS[i % #SPOTS + 1] or i % 6) * 4
  return X + FX * a + FY * -16, Y + FY * a - FX * -16
end
if LIST then COUNT = #LIST end
local cars = {}
READY = {}
try('noon again', game.time, HOUR or 13, 0)
local function bring(i)
  if i < 0 or i >= COUNT then return end
  local x, y = slot(i)
  for n = 1, 4 do
    local ok, car = pcall(vehicle.spawn_recipe, 'zion2', LIST and LIST[i + 1] or (i < COUNT1 and BASE + i or BASE2 + i - COUNT1), x, y, Z + 0.4, 270)
    if ok and car then cars[i] = car pcall(entity.turn, car, 270) return end
    if n == 4 then log(at(), "NO CAR", i, tostring(car)) end
    wait(300)
  end
end
for i = 0, 2 do bring(i) end
wait(4000)
for i = 0, COUNT - 1 do
  local c = cars[i]
  if c then
    log(at(), "SHOT", i)
    local stop = os.clock() + (STAY or 1.5)
    while os.clock() < stop do
      local x, y, z = entity.position(c)
      local b = math.rad(entity.heading(c))
      local fx, fy = -math.sin(b), math.cos(b)
      pcall(camera.look, x - fx * 5.2 - fy * SIDE, y - fy * 5.2 + fx * SIDE, z + (UP or 0.75), x - fx * 2.2 - fy * SIDE, y - fy * 2.2 + fx * SIDE, z + (AIM or 0.5), FOV or 14)
      wait(0)
    end
    pcall(entity.delete, c)
    wait(60)
  end
  bring(i + 3)
end
log("RIG DONE")
wait(2500)
