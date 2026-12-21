-- moving traffic at night, filmed from behind
try("night", game.time, 23, 0)
wait(6000)
local function cars()
  local t = {}
  local ok, text = pcall(object.near, X, Y, Z, 250)
  if not ok then log("near " .. tostring(text)) return t end
  for h, x, y, z in text:gmatch("vehicle (%x+) (%S+) (%S+) (%S+)") do t[#t + 1] = { h = h, x = tonumber(x), y = tonumber(y), z = tonumber(z) } end
  return t
end
local shots = 0
local stop = os.clock() + 70
while os.clock() < stop and shots < (SHOTS or 8) do
  local a = cars() wait(250) local b = cars()
  local best
  for _, p in ipairs(b) do for _, q in ipairs(a) do
    if p.h == q.h then
      local dx, dy = p.x - q.x, p.y - q.y
      local d = math.sqrt(dx * dx + dy * dy)
      if d > 0.5 and d < 10 and (not best or d < best.d) then best = { d = d, p = p, dx = dx / d, dy = dy / d, v = d / 0.25 } end
    end
  end end
  if best then
    shots = shots + 1
    local p = best.p
    log(at(), "view", "traffic" .. shots .. string.format(" %s v %.1f of %d", p.h, best.v, #b))
    local last, t0c = p, os.clock()
    for _ = 1, 24 do
      for _, q in ipairs(cars()) do if q.h == p.h and math.abs(q.x - last.x) + math.abs(q.y - last.y) < 8 then
        local dx, dy = q.x - last.x, q.y - last.y
        local d = math.sqrt(dx * dx + dy * dy)
        if d > 0.15 then best.dx, best.dy = dx / d, dy / d end
        last = q
      end end
      pcall(camera.look, last.x - best.dx * 8, last.y - best.dy * 8, last.z + 2.2, last.x, last.y, last.z + 0.4, 50)
      wait(100)
    end
  else wait(500) end
end
log("RIG DONE")
wait(3000)
