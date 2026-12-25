-- Календарь по ссылке iCal (Google, Outlook, iCloud и другие). Только чтение.
-- Ссылка секретная: она не попадает в ответы, статус и журнал.
local REFRESH_MS = 10 * 60 * 1000
local RETRY_MS = 60 * 1000
local STEP_MS = 500
local CHUNK = 32 * 1024
local DAY = 86400

local MONTHS = { 'января', 'февраля', 'марта', 'апреля', 'мая', 'июня', 'июля', 'августа',
  'сентября', 'октября', 'ноября', 'декабря' }
local ON_WEEKDAY = { 'в понедельник', 'во вторник', 'в среду', 'в четверг', 'в пятницу', 'в субботу', 'в воскресенье' }
local WEEKDAY = { 'понедельник', 'вторник', 'среда', 'четверг', 'пятница', 'суббота', 'воскресенье' }

-- Даты. День — число дней с 1970-01-01, день недели 0 = понедельник.

local function days(y, m, d)
  if m <= 2 then y = y - 1 end
  local era = y // 400
  local yoe = y - era * 400
  local doy = (153 * ((m + 9) % 12) + 2) // 5 + d - 1
  return era * 146097 + yoe * 365 + yoe // 4 - yoe // 100 + doy - 719468
end

local function civil(z)
  z = z + 719468
  local era = z // 146097
  local doe = z - era * 146097
  local yoe = (doe - doe // 1460 + doe // 36524 - doe // 146096) // 365
  local doy = doe - (365 * yoe + yoe // 4 - yoe // 100)
  local mp = (5 * doy + 2) // 153
  local d = doy - (153 * mp + 2) // 5 + 1
  local m = mp < 10 and mp + 3 or mp - 9
  local y = yoe + era * 400
  if m <= 2 then y = y + 1 end
  return y, m, d
end

local function weekday(z) return (z + 3) % 7 end

local function month_len(y, m)
  return days(m == 12 and y + 1 or y, m == 12 and 1 or m + 1, 1) - days(y, m, 1)
end

-- n-й (с конца, если n < 0) день недели месяца.
local function nth_weekday(y, m, wd, n)
  if n > 0 then
    local first = days(y, m, 1)
    return first + (wd - weekday(first)) % 7 + (n - 1) * 7
  end
  local last = days(y, m, 1) + month_len(y, m) - 1
  return last - (weekday(last) - wd) % 7 + (n + 1) * 7
end

-- Часовые пояса. Пояс — список правил перехода, как VTIMEZONE:
-- start (местные секунды первого перехода), from и to (смещения), month/n/wd (ежегодный повтор).

local function fixed(minutes)
  local off = minutes * 60
  return { { start = -1e11, from = off, to = off } }
end

local function yearly(month, n, wd, sec, from, to)
  return { start = nth_weekday(1970, month, wd, n) * DAY + sec, from = from, to = to, month = month, n = n, wd = wd }
end

local function eu(minutes)
  local std = minutes * 60
  return { yearly(3, -1, 6, 3600 + std, std, std + 3600), yearly(10, -1, 6, 7200 + std, std + 3600, std) }
end

local function us(minutes)
  local std = minutes * 60
  return { yearly(3, 2, 6, 7200, std, std + 3600), yearly(11, 1, 6, 7200, std + 3600, std) }
end

local ZONES = {
  { fixed, 0, 'UTC Etc/UTC GMT Etc/GMT Atlantic/Reykjavik' },
  { fixed, 120, 'Europe/Kaliningrad Africa/Johannesburg' },
  { fixed, 180, 'Europe/Moscow Europe/Minsk Europe/Istanbul Europe/Simferopol Europe/Kirov Europe/Volgograd '
    .. 'Asia/Riyadh Asia/Qatar Asia/Baghdad' },
  { fixed, 210, 'Asia/Tehran' },
  { fixed, 240, 'Europe/Samara Europe/Saratov Europe/Astrakhan Europe/Ulyanovsk Asia/Dubai Asia/Tbilisi '
    .. 'Asia/Yerevan Asia/Baku' },
  { fixed, 270, 'Asia/Kabul' },
  { fixed, 300, 'Asia/Yekaterinburg Asia/Tashkent Asia/Samarkand Asia/Ashgabat Asia/Dushanbe Asia/Almaty '
    .. 'Asia/Aqtau Asia/Aqtobe Asia/Atyrau Asia/Oral Asia/Karachi' },
  { fixed, 330, 'Asia/Kolkata Asia/Calcutta' },
  { fixed, 360, 'Asia/Omsk Asia/Bishkek' },
  { fixed, 420, 'Asia/Novosibirsk Asia/Barnaul Asia/Tomsk Asia/Novokuznetsk Asia/Krasnoyarsk Asia/Bangkok '
    .. 'Asia/Jakarta Asia/Ho_Chi_Minh' },
  { fixed, 480, 'Asia/Irkutsk Asia/Shanghai Asia/Hong_Kong Asia/Singapore Asia/Taipei Asia/Ulaanbaatar' },
  { fixed, 540, 'Asia/Tokyo Asia/Seoul Asia/Chita Asia/Yakutsk' },
  { fixed, 600, 'Asia/Vladivostok Australia/Brisbane' },
  { fixed, 660, 'Asia/Magadan Asia/Sakhalin Asia/Srednekolymsk' },
  { fixed, 720, 'Asia/Kamchatka Asia/Anadyr' },
  { fixed, -180, 'America/Argentina/Buenos_Aires America/Sao_Paulo America/Montevideo' },
  { fixed, -300, 'America/Bogota America/Lima America/Panama' },
  { fixed, -360, 'America/Mexico_City America/Guatemala America/Costa_Rica' },
  { fixed, -420, 'America/Phoenix' },
  { fixed, -600, 'Pacific/Honolulu' },
  { eu, 0, 'Europe/London Europe/Dublin Europe/Lisbon Atlantic/Canary' },
  { eu, 60, 'Europe/Paris Europe/Berlin Europe/Madrid Europe/Rome Europe/Amsterdam Europe/Brussels Europe/Vienna '
    .. 'Europe/Warsaw Europe/Prague Europe/Budapest Europe/Belgrade Europe/Podgorica Europe/Sarajevo Europe/Zagreb '
    .. 'Europe/Ljubljana Europe/Skopje Europe/Tirane Europe/Stockholm Europe/Oslo Europe/Copenhagen Europe/Zurich '
    .. 'Europe/Luxembourg Europe/Monaco Europe/Malta Europe/Bratislava' },
  { eu, 120, 'Europe/Athens Europe/Helsinki Europe/Sofia Europe/Bucharest Europe/Riga Europe/Tallinn Europe/Vilnius '
    .. 'Europe/Kyiv Europe/Kiev Europe/Chisinau Asia/Nicosia Europe/Nicosia' },
  { us, -240, 'America/Halifax' },
  { us, -300, 'America/New_York America/Toronto America/Montreal America/Detroit' },
  { us, -360, 'America/Chicago America/Winnipeg' },
  { us, -420, 'America/Denver America/Edmonton' },
  { us, -480, 'America/Los_Angeles America/Vancouver' },
  { us, -540, 'America/Anchorage' },
}

local builtin_cache = {}
local function builtin(name)
  if type(name) ~= 'string' or name == '' then return nil end
  if builtin_cache[name] ~= nil then return builtin_cache[name] or nil end
  for _, row in ipairs(ZONES) do
    for id in row[3]:gmatch('%S+') do
      if id == name then
        builtin_cache[name] = row[1](row[2])
        return builtin_cache[name]
      end
    end
  end
  builtin_cache[name] = false
end

local function find_offset(zone, t)
  local best_at, best, first_at, first
  local year = civil(t // DAY)
  for _, rule in ipairs(zone) do
    if not first_at or rule.start < first_at then first_at, first = rule.start, rule.from end
    local function onset(at)
      if at <= t and at >= rule.start and (not rule.till or at <= rule.till)
        and (not best_at or at > best_at) then
        best_at, best = at, rule.to
      end
    end
    onset(rule.start)
    if rule.dates then
      for _, at in ipairs(rule.dates) do onset(at) end
    end
    if rule.month then
      local sec = rule.start % DAY
      local till_year = rule.till and civil(rule.till // DAY)
      local last = till_year and math.min(year, till_year) or year
      for y = last - 1, last do
        onset(nth_weekday(y, rule.month, rule.wd, rule.n) * DAY + sec)
      end
    end
  end
  return best or first or 0
end

-- Смещение пояса (секунды) для местного времени t. Переходы бывают по границам получасов,
-- поэтому ответ запоминается: в большом календаре это тысячи одинаковых вычислений.
local function offset(zone, t)
  local memo = zone.memo
  if not memo then memo = {}; zone.memo = memo end
  local key = t // 1800
  local off = memo[key]
  if not off then off = find_offset(zone, t); memo[key] = off end
  return off
end

-- Пояс колонки. Если название незнакомо, берётся пояс из самого календаря.
local home_name = type(jarvis.info) == 'table' and jarvis.info.timezone or ''
local home, home_unknown = builtin(home_name), false

local cals = {}

local function home_zone()
  if home then return home end
  for _, cal in pairs(cals) do
    if cal.zones[home_name] then home_unknown = false; return cal.zones[home_name] end
  end
  home_unknown = true
  for _, cal in pairs(cals) do
    local zone = builtin(cal.tz) or cal.zones[cal.tz]
    if zone then return zone end
  end
  return fixed(0)
end

local function to_utc(zone, local_sec) return local_sec - offset(zone, local_sec) end
local function to_home(zone, utc) return utc + offset(zone, utc + offset(zone, utc)) end

local function now_sec() return math.floor(jarvis.now() / 1000) end

-- Разбор ICS.

local function parse_time(value)
  local y, m, d, rest = value:match('^(%d%d%d%d)(%d%d)(%d%d)(.*)$')
  if not y then return nil end
  local day = days(tonumber(y), tonumber(m), tonumber(d))
  local h, mi, s, z = rest:match('^T(%d%d)(%d%d)(%d%d)(Z?)')
  if not h then return { day = day, sec = 0, allday = true } end
  return { day = day, sec = h * 3600 + mi * 60 + s, utc = z == 'Z' or nil }
end

local function parse_offset(value)
  local sign, h, m = value:match('^([+-])(%d%d)(%d%d)')
  if not sign then return 0 end
  local off = h * 3600 + m * 60
  return sign == '-' and -off or off
end

local function parse_duration(value)
  local total = 0
  local date, time = value:match('^%+?P([^T]*)T?(.*)$')
  if not date then return nil end
  for n, unit in date:gmatch('(%d+)([WD])') do total = total + n * (unit == 'W' and 7 * DAY or DAY) end
  for n, unit in time:gmatch('(%d+)([HMS])') do
    total = total + n * (unit == 'H' and 3600 or unit == 'M' and 60 or 1)
  end
  return total
end

local WD = { MO = 0, TU = 1, WE = 2, TH = 3, FR = 4, SA = 5, SU = 6 }

local function int_list(value)
  if not value then return nil end
  local out = {}
  for n in value:gmatch('[+-]?%d+') do out[#out + 1] = math.tointeger(tonumber(n)) end
  return #out > 0 and out or nil
end

local function parse_rule(value)
  local raw = {}
  for k, v in value:gmatch('([%w-]+)=([^;]+)') do raw[k:upper()] = v:upper() end
  local freq = raw.FREQ
  if freq ~= 'DAILY' and freq ~= 'WEEKLY' and freq ~= 'MONTHLY' and freq ~= 'YEARLY' then return nil end
  local rule = {
    freq = freq,
    interval = math.max(1, math.tointeger(tonumber(raw.INTERVAL)) or 1),
    count = math.tointeger(tonumber(raw.COUNT)),
    till = raw.UNTIL and parse_time(raw.UNTIL),
    wkst = WD[raw.WKST] or 0,
    monthday = int_list(raw.BYMONTHDAY),
    month = int_list(raw.BYMONTH),
    setpos = int_list(raw.BYSETPOS),
  }
  if raw.BYDAY then
    rule.byday = {}
    for n, wd in raw.BYDAY:gmatch('([+-]?%d*)(%a%a)') do
      if WD[wd] then rule.byday[#rule.byday + 1] = { n = math.tointeger(tonumber(n)) or 0, wd = WD[wd] } end
    end
  end
  return rule
end

local function unescape(s)
  return (s:gsub('\\(.)', function(c) return (c == 'n' or c == 'N') and ' ' or c end))
end

-- Первые n знаков строки (не байт).
local function cut(s, n)
  local len = utf8.len(s)
  if not len or len <= n then return s end
  return s:sub(1, utf8.offset(s, n + 1) - 1)
end

local function clean(s)
  s = unescape(s):gsub('%c', ' '):gsub(' +', ' '):gsub('^ ', ''):gsub(' $', '')
  if not utf8.len(s) then return '' end
  return cut(s, 80)
end

local WANTED = {}
for name in ('BEGIN END UID SUMMARY LOCATION DTSTART DTEND DURATION RRULE RDATE EXDATE RECURRENCE-ID STATUS '
  .. 'TZID TZOFFSETFROM TZOFFSETTO X-WR-TIMEZONE'):gmatch('%S+') do
  WANTED[name] = true
end

-- «ИМЯ;ПАРАМЕТРЫ:значение», двоеточие внутри кавычек не считается.
local function split(line)
  local quoted = false
  for pos, c in line:gmatch('()([":])') do
    if c == '"' then
      quoted = not quoted
    elseif not quoted then
      return line:sub(1, pos - 1), line:sub(pos + 1)
    end
  end
end

local function tzid_of(params)
  local id = params:match(';TZID="([^"]*)"') or params:match(';TZID=([^;:]+)')
  return id
end

local function new_parser()
  return { events = {}, moved = {}, zones = {}, tz = nil, stack = {}, pending = nil, carry = '',
    cutoff = now_sec() // DAY - 2, horizon = now_sec() // DAY + 400, seen = false }
end

local function key_of(t)
  return tostring(t.day) .. ':' .. tostring(t.sec)
end

local function finish_event(p, e)
  if not e.start then return end
  if e.rid then
    -- Перенесённое или отменённое повторение: у основной серии его пропускаем.
    local uid = e.uid or ''
    p.moved[uid] = p.moved[uid] or {}
    table.insert(p.moved[uid], e.rid)
  end
  if e.cancelled then return end
  local start = e.start
  local dur = e.dur
  if e.fin then dur = (e.fin.day - start.day) * DAY + e.fin.sec - start.sec end
  if not dur or dur < 0 then dur = start.allday and DAY or 0 end
  if start.allday and dur < DAY then dur = DAY end
  local last = start.day + (start.sec + dur) // DAY
  local rule = not e.rid and e.rule or nil
  if rule then
    if rule.till and rule.till.day + dur // DAY < p.cutoff then return end
    if start.day > p.horizon then return end
  elseif last < p.cutoff or start.day > p.horizon then
    return
  end
  p.events[#p.events + 1] = {
    uid = e.uid or '', title = e.title ~= '' and e.title or 'Без названия', place = e.place,
    start = start, dur = dur, rule = rule, skip = e.skip, extra = not e.rid and e.extra or nil,
  }
end

local function finish_zone(p, z)
  if z.id and #z.rules > 0 then p.zones[z.id] = z.rules end
end

local function finish_observance(z, o)
  if not o.start then return end
  local start = o.start.day * DAY + o.start.sec
  local rule = { start = start, from = o.from or o.to or 0, to = o.to or 0, dates = o.dates }
  local r = o.rule
  if r and r.freq == 'YEARLY' then
    local _, m, d = civil(o.start.day)
    rule.month = r.month and r.month[1] or m
    if r.byday and r.byday[1] then
      local by = r.byday[1]
      rule.wd = by.wd
      rule.n = by.n ~= 0 and by.n or (r.monthday and (r.monthday[1] - 1) // 7 + 1) or (d - 1) // 7 + 1
    else
      rule.month = nil
    end
    if rule.month and r.till then rule.till = r.till.day * DAY + r.till.sec + rule.from end
  end
  z.rules[#z.rules + 1] = rule
end

local function property(p, line)
  local head, value = split(line)
  if not head then return end
  local name = head:match('^[%w-]+'):upper()
  local top = p.stack[#p.stack]
  if name == 'BEGIN' then
    local kind = value:upper()
    if kind == 'VCALENDAR' then p.seen = true end
    local node = { kind = kind }
    if kind == 'VTIMEZONE' then node.rules = {} end
    p.stack[#p.stack + 1] = node
  elseif name == 'END' then
    local node = table.remove(p.stack)
    if not node then return end
    if node.kind == 'VEVENT' then
      finish_event(p, node)
    elseif node.kind == 'VTIMEZONE' then
      finish_zone(p, node)
    elseif node.kind == 'STANDARD' or node.kind == 'DAYLIGHT' then
      local zone = p.stack[#p.stack]
      if zone and zone.rules then finish_observance(zone, node) end
    end
  elseif name == 'X-WR-TIMEZONE' then
    p.tz = value
  elseif not top then
    return
  elseif top.kind == 'VTIMEZONE' then
    if name == 'TZID' then top.id = value end
  elseif top.kind == 'STANDARD' or top.kind == 'DAYLIGHT' then
    if name == 'DTSTART' then top.start = parse_time(value)
    elseif name == 'TZOFFSETFROM' then top.from = parse_offset(value)
    elseif name == 'TZOFFSETTO' then top.to = parse_offset(value)
    elseif name == 'RRULE' then top.rule = parse_rule(value)
    elseif name == 'RDATE' then
      top.dates = top.dates or {}
      for part in value:gmatch('[^,]+') do
        local t = parse_time(part)
        if t then top.dates[#top.dates + 1] = t.day * DAY + t.sec end
      end
    end
  elseif top.kind == 'VEVENT' then
    if name == 'UID' then top.uid = value
    elseif name == 'SUMMARY' then top.title = clean(value)
    elseif name == 'LOCATION' then local place = clean(value); if place ~= '' then top.place = cut(place, 60) end
    elseif name == 'STATUS' then top.cancelled = value:upper() == 'CANCELLED' or nil
    elseif name == 'RRULE' then top.rule = parse_rule(value)
    elseif name == 'DURATION' then top.dur = parse_duration(value)
    elseif name == 'DTSTART' or name == 'DTEND' or name == 'RECURRENCE-ID' then
      local t = parse_time(value)
      if not t then return end
      t.tz = tzid_of(head)
      if name == 'DTSTART' then top.start = t elseif name == 'DTEND' then top.fin = t else top.rid = t end
    elseif name == 'EXDATE' or name == 'RDATE' then
      local field = name == 'EXDATE' and 'skip' or 'extra'
      local tz = tzid_of(head)
      for part in value:gmatch('[^,]+') do
        local t = parse_time(part)
        if t then
          t.tz = tz
          top[field] = top[field] or {}
          table.insert(top[field], t)
        end
      end
    end
  end
end

local function feed_line(p, line)
  if line:byte(-1) == 13 then line = line:sub(1, -2) end
  local first = line:byte(1)
  if first == 32 or first == 9 then
    if p.pending and #p.pending < 4000 then p.pending = p.pending .. line:sub(2) end
    return
  end
  if p.pending then property(p, p.pending) end
  local name = line:match('^[%w-]+')
  p.pending = name and WANTED[name:upper()] and line or nil
end

local function feed(p, text)
  if not p.started then
    p.started = true
    text = text:gsub('^\239\187\191', '')
  end
  text = p.carry .. text
  local from = 1
  while true do
    local at = text:find('\n', from, true)
    if not at then break end
    feed_line(p, text:sub(from, at - 1))
    from = at + 1
  end
  p.carry = text:sub(from)
end

local function close_parser(p)
  feed(p, '\n')
  if p.pending then property(p, p.pending); p.pending = nil end
end

local B64 = {}
do
  local alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/'
  for i = 1, #alphabet do B64[alphabet:byte(i)] = i - 1 end
end

local function decode(s)
  local out, n, byte, char = {}, 0, string.byte, string.char
  for i = 1, #s, 4 do
    local a, b, c, d = byte(s, i, i + 3)
    local v = (B64[a] << 18) | (B64[b] << 12) | ((B64[c] or 0) << 6) | (B64[d] or 0)
    n = n + 1
    if c == 61 then
      out[n] = char(v >> 16)
    elseif d == 61 then
      out[n] = char(v >> 16, (v >> 8) & 255)
    else
      out[n] = char(v >> 16, (v >> 8) & 255, v & 255)
    end
  end
  return table.concat(out)
end

-- Загрузка. Большой календарь разбирается порциями, чтобы уложиться в лимит Lua на вызов.

local state = { job = nil, updated = nil, error = nil, tried = false, generation = 0 }

local function sources()
  local out = {}
  for i, key in ipairs({ 'url', 'url2', 'url3' }) do
    local url = jarvis.settings[key]
    if type(url) == 'string' then
      url = url:gsub('%s', ''):gsub('^[Ww][Ee][Bb][Cc][Aa][Ll][Ss]?://', 'https://')
      if url ~= '' then out[#out + 1] = { slot = i, url = url } end
    end
  end
  return out
end

local function fetch(url)
  if not url:match('^https?://') then return nil, 'это не ссылка, она должна начинаться с https:// или webcal://' end
  local ok, res = pcall(jarvis.fetch, url, { timeout_ms = 15000, response_encoding = 'base64' })
  if not ok then
    local text = tostring(res)
    if text:find('network_allow', 1, true) then
      return nil, 'этот сервис календаря плагину не разрешён, список поддерживаемых есть в описании'
    end
    if text:find('МБ', 1, true) then return nil, 'календарь больше 4 МБ' end
    return nil, 'нет связи с сервером календаря'
  end
  if not res.ok then
    if res.status == 404 or res.status == 401 or res.status == 403 then
      return nil, 'ссылка не открывается (код ' .. res.status .. '), скопируйте её заново'
    end
    return nil, 'сервер календаря ответил ошибкой ' .. tostring(res.status)
  end
  return res.body_base64 or ''
end

local function hm(utc)
  local t = to_home(home_zone(), utc) % DAY
  return string.format('%d:%02d', t // 3600, t % 3600 // 60)
end

local occurrences

local function plural(n, one, few, many)
  local d, h = n % 10, n % 100
  if d == 1 and h ~= 11 then return one end
  if d >= 2 and d <= 4 and (h < 12 or h > 14) then return few end
  return many
end

local function update_status()
  if #sources() == 0 then
    jarvis.status('Вставьте ссылку на календарь в настройках плагина.')
  elseif state.error then
    jarvis.status('Ошибка: ' .. state.error .. '.')
  elseif state.updated then
    local today = to_home(home_zone(), now_sec()) // DAY
    local n = #occurrences(today, today + 14)
    local text = 'Подключён. Событий на 2 недели: ' .. n .. '. Обновлён в ' .. hm(state.updated) .. '.'
    if home_unknown then text = text .. ' Пояс «' .. home_name .. '» незнаком, проверьте время событий.' end
    jarvis.status(text)
  else
    jarvis.status('Загружаю календарь…')
  end
end

local start_refresh

local function complete(job)
  state.job = nil
  state.tried = true
  state.error = job.error
  if not job.error then state.updated = now_sec() end
  update_status()
  if job.error and not job.retried then
    local generation = state.generation
    jarvis.timers.after(RETRY_MS, function()
      if generation == state.generation and state.error and not state.job then start_refresh(true) end
    end)
  end
end

-- Делает часть работы. Возвращает true, когда загрузка закончена.
local function advance(job, budget)
  if state.job ~= job then return true end
  local began = jarvis.now()
  local deadline = began + budget
  local fetched = false
  while true do
    local source = job.sources[job.index]
    if not source then complete(job); return true end
    if not job.body then
      if fetched and jarvis.now() - began > 5000 then return false end
      local at = jarvis.now()
      local body, err = fetch(source.url)
      deadline = deadline + (jarvis.now() - at)
      fetched = true
      if body then
        job.body, job.pos, job.parser = body, 1, new_parser()
      else
        job.error = err
        job.index = job.index + 1
      end
    else
      local p = job.parser
      if job.pos <= #job.body then
        feed(p, decode(job.body:sub(job.pos, job.pos + CHUNK - 1)))
        job.pos = job.pos + CHUNK
        if not p.seen then
          job.error = 'по ссылке не календарь: нужна именно ссылка в формате iCal (ICS)'
          job.body = nil
          job.index = job.index + 1
        end
      else
        close_parser(p)
        if p.seen then
          cals[source.slot] = { events = p.events, moved = p.moved, zones = p.zones, tz = p.tz }
        else
          job.error = 'по ссылке не календарь: нужна именно ссылка в формате iCal (ICS)'
        end
        job.body = nil
        job.index = job.index + 1
      end
    end
    if jarvis.now() >= deadline then
      if job.sources[job.index] then return false end
    end
  end
end

local function continue(job)
  local ok, done = pcall(advance, job, STEP_MS)
  if not ok then
    if state.job == job then
      job.error = 'не получилось разобрать календарь'
      jarvis.log('календарь: сбой разбора: ' .. tostring(done))
      complete(job)
    end
  elseif not done then
    jarvis.timers.after(100, function() continue(job) end)
  end
end

-- Начинает загрузку; при inline = миллисекунды часть работы делается сразу.
start_refresh = function(retried, inline)
  local list = sources()
  if #list == 0 then update_status(); return nil end
  local job = state.job
  if job and jarvis.now() - job.started <= 180000 then return job end
  job = { sources = list, index = 1, started = jarvis.now(), retried = retried }
  state.job = job
  if inline then
    local ok, done = pcall(advance, job, inline)
    if ok and done then return job end
  end
  jarvis.timers.after(100, function() continue(job) end)
  return job
end

-- Повторения.

local function has(list, value)
  for _, v in ipairs(list) do
    if v == value then return true end
  end
  return false
end

local function byday_match(rule, day, d, len)
  local wd = weekday(day)
  for _, by in ipairs(rule.byday) do
    if by.wd == wd then
      if by.n == 0 or (by.n > 0 and (d - 1) // 7 + 1 == by.n) or (by.n < 0 and (len - d) // 7 + 1 == -by.n) then
        return true
      end
    end
  end
  return false
end

-- Подходит ли день внутри месяца (без учёта BYSETPOS).
local function in_month(rule, day, start_d)
  local y, m, d = civil(day)
  local len = month_len(y, m)
  if rule.monthday then
    local found = false
    for _, n in ipairs(rule.monthday) do
      if d == n or (n < 0 and d == len + n + 1) then found = true end
    end
    if not found then return false end
  end
  if rule.byday then return byday_match(rule, day, d, len) end
  return rule.monthday ~= nil or d == start_d
end

local function matches(rule, start, day)
  if day < start then return false end
  if day == start then return true end
  -- Быстрый отсев: у еженедельных серий большинство дней не подходит по дню недели.
  if rule.freq == 'WEEKLY' then
    local wd, ok = weekday(day), false
    if not rule.byday then
      ok = wd == weekday(start)
    else
      for _, by in ipairs(rule.byday) do
        if by.wd == wd then ok = true end
      end
    end
    if not ok then return false end
  end
  local y, m, d = civil(day)
  local sy, sm, sd = civil(start)
  local freq = rule.freq
  if freq == 'DAILY' then
    if (day - start) % rule.interval ~= 0 then return false end
    if rule.month and not has(rule.month, m) then return false end
    if rule.monthday and not has(rule.monthday, d) then return false end
    return not rule.byday or byday_match(rule, day, d, month_len(y, m))
  end
  if freq == 'WEEKLY' then
    local week = day - (weekday(day) - rule.wkst) % 7
    local first = start - (weekday(start) - rule.wkst) % 7
    if ((week - first) // 7) % rule.interval ~= 0 then return false end
    return not rule.month or has(rule.month, m)
  end
  if freq == 'MONTHLY' then
    if ((y * 12 + m) - (sy * 12 + sm)) % rule.interval ~= 0 then return false end
    if rule.month and not has(rule.month, m) then return false end
  else
    if (y - sy) % rule.interval ~= 0 then return false end
    if rule.month then
      if not has(rule.month, m) then return false end
    elseif m ~= sm then
      return false
    end
  end
  if not in_month(rule, day, sd) then return false end
  if rule.setpos then
    local list, at = {}, 0
    local first = days(y, m, 1)
    for other = first, first + month_len(y, m) - 1 do
      if in_month(rule, other, sd) then
        list[#list + 1] = other
        if other == day then at = #list end
      end
    end
    for _, pos in ipairs(rule.setpos) do
      if pos == at or (pos < 0 and #list + pos + 1 == at) then return true end
    end
    return false
  end
  return true
end

-- Последний день серии с COUNT: считается один раз.
local function last_day(rule, start)
  if rule.last then return rule.last end
  local n, day = 0, start
  while day < start + 366 * 40 do
    if matches(rule, start, day) then
      n = n + 1
      if n >= rule.count then break end
    end
    day = day + 1
  end
  rule.last = day
  return day
end

local function zone_of(cal, t)
  if t.utc then return fixed(0) end
  if t.tz then return cal.zones[t.tz] or builtin(t.tz) or home_zone() end
  return home_zone()
end

-- Ключ для сравнения повторений: дата для событий на весь день, иначе момент UTC.
local function moment(cal, t)
  if t.allday then return key_of(t) end
  return to_utc(zone_of(cal, t), t.day * DAY + t.sec)
end

-- События, попадающие в дни [from, to) по поясу колонки; wanted(title) отсеивает лишние заранее.
occurrences = function(from, to, wanted)
  local zone = home_zone()
  local from_utc, to_utc_ = to_utc(zone, from * DAY), to_utc(zone, to * DAY)
  local out, seen = {}, {}
  for slot = 1, 3 do
    local cal = cals[slot]
    for _, e in ipairs(cal and cal.events or {}) do
      if wanted and not wanted(e.title) then goto next_event end
      local start, rule = e.start, e.rule
      local event_zone = not start.allday and zone_of(cal, start) or nil
      local skip = nil
      local function emit(day)
        local item
        if start.allday then
          local len = math.max(1, e.dur // DAY)
          if day >= to or day + len <= from then return end
          item = { allday = true, day = math.max(day, from), start = to_utc(zone, day * DAY),
            fin = to_utc(zone, (day + len) * DAY), sec = -1 }
        else
          local at = to_utc(event_zone, day * DAY + start.sec)
          local fin = at + math.max(e.dur, 1)
          if at >= to_utc_ or fin <= from_utc then return end
          local here = to_home(zone, at)
          item = { day = math.max(here // DAY, from), start = at, fin = fin, sec = here % DAY }
          if here // DAY < from then item.sec = -1; item.since = true end
        end
        item.title, item.place = e.title, e.place
        local key = item.title .. '|' .. item.start
        if not seen[key] then
          seen[key] = true
          out[#out + 1] = item
        end
      end
      if not rule and not e.extra then
        emit(start.day)
      else
        skip = {}
        for _, t in ipairs(e.skip or {}) do skip[moment(cal, t)] = true end
        for _, t in ipairs(cal.moved[e.uid] or {}) do skip[moment(cal, t)] = true end
        local skipping = next(skip) ~= nil
        local function try(t)
          if not (skipping and skip[moment(cal, t)]) then emit(t.day) end
        end
        local function at_day(day) return { day = day, sec = start.sec, allday = start.allday, utc = start.utc, tz = start.tz } end
        if not rule then
          try(start)
        else
          local span = e.dur // DAY + 2
          local first = math.max(start.day, from - span)
          local last = to + 2
          if rule.count then last = math.min(last, last_day(rule, start.day)) end
          if rule.till then last = math.min(last, rule.till.day + 1) end
          for day = first, last do
            if matches(rule, start.day, day) then
              local t = at_day(day)
              local within = true
              if rule.till and day >= rule.till.day - 1 then
                if start.allday or rule.till.allday then
                  within = day <= rule.till.day
                else
                  local till = rule.till.utc and rule.till.day * DAY + rule.till.sec
                    or to_utc(event_zone, rule.till.day * DAY + rule.till.sec)
                  within = to_utc(event_zone, day * DAY + start.sec) <= till
                end
              end
              if within then try(t) end
            end
          end
        end
        for _, t in ipairs(e.extra or {}) do
          try(t)
        end
      end
      ::next_event::
    end
  end
  table.sort(out, function(a, b)
    if a.day ~= b.day then return a.day < b.day end
    if a.sec ~= b.sec then return a.sec < b.sec end
    return a.title < b.title
  end)
  return out
end

-- Ответы.

local function today_day() return to_home(home_zone(), now_sec()) // DAY end

local function date_name(day)
  local _, m, d = civil(day)
  return d .. ' ' .. MONTHS[m]
end

local function day_name(day, today)
  if day == today then return 'сегодня' end
  if day == today + 1 then return 'завтра' end
  if day == today + 2 then return 'послезавтра' end
  if day > today and day < today + 7 then return ON_WEEKDAY[weekday(day) + 1] end
  return date_name(day)
end

local function capital(s)
  local first = { ['с'] = 'С', ['з'] = 'З', ['п'] = 'П', ['в'] = 'В' }
  local head = s:sub(1, utf8.offset(s, 2) - 1)
  return (first[head] or head:upper()) .. s:sub(#head + 1)
end

local function clock(sec)
  return string.format('%d:%02d', sec // 3600, sec % 3600 // 60)
end

local function phrase(item)
  if item.allday then return 'весь день ' .. item.title end
  if item.since then return 'идёт ' .. item.title end
  return 'в ' .. clock(item.sec) .. ' ' .. item.title
end

local function not_ready()
  if #sources() == 0 then
    return 'Календарь не подключён. Вставьте ссылку на него в настройках плагина «Календарь».'
  end
  if next(cals) == nil then
    if not state.job then start_refresh(false) end
    if state.error then return 'Не удалось загрузить календарь: ' .. state.error .. '.' end
    return 'Календарь ещё загружается, спросите через минуту.'
  end
end

local function stale()
  if state.error and state.updated and now_sec() - state.updated > 3 * 3600 then
    return ' Календарь давно не обновлялся.'
  end
  if state.error and not state.updated then return ' Часть календарей не загрузилась.' end
  return ''
end

local function list_phrases(items, limit)
  local out = {}
  for i = 1, math.min(#items, limit) do out[#out + 1] = phrase(items[i]) end
  local text = table.concat(out, ', ')
  if #items > limit then text = text .. ' и ещё ' .. (#items - limit) end
  return text
end

local function say_day(shift)
  local problem = not_ready()
  if problem then return problem end
  local today = today_day()
  local day = today + shift
  local items = occurrences(day, day + 1)
  local name = capital(day_name(day, today))
  local past = 0
  if shift == 0 then
    local now, left = now_sec(), {}
    for _, item in ipairs(items) do
      if item.allday or item.fin > now then left[#left + 1] = item else past = past + 1 end
    end
    items = left
  end
  if #items == 0 then
    if past > 0 then return 'На сегодня всё, больше событий нет.' .. stale() end
    return name .. ' в календаре ничего нет.' .. stale()
  end
  local head = past > 0 and 'Сегодня осталось ' or name .. ' '
  return head .. #items .. ' ' .. plural(#items, 'событие', 'события', 'событий') .. ': '
    .. list_phrases(items, 8) .. '.' .. stale()
end

local function say_week()
  local problem = not_ready()
  if problem then return problem end
  local today, now = today_day(), now_sec()
  local out, shown, total = {}, 0, 0
  local current, group = nil, {}
  local function flush()
    if current then out[#out + 1] = capital(day_name(current, today)) .. ' ' .. table.concat(group, ', ') .. '.' end
    group = {}
  end
  for _, item in ipairs(occurrences(today, today + 7)) do
    if item.allday or item.fin > now then
      total = total + 1
      if shown < 12 then
        if item.day ~= current then flush(); current = item.day end
        group[#group + 1] = phrase(item)
        shown = shown + 1
      end
    end
  end
  flush()
  if total == 0 then return 'На ближайшую неделю в календаре ничего нет.' .. stale() end
  if total > shown then out[#out + 1] = 'И ещё ' .. (total - shown) .. '.' end
  return table.concat(out, ' ') .. stale()
end

local function say_next()
  local problem = not_ready()
  if problem then return problem end
  local today, now = today_day(), now_sec()
  local found
  for _, item in ipairs(occurrences(today, today + 62)) do
    if (not item.allday and item.start > now) or (item.allday and item.day > today) then
      if not found or item.start < found.start then found = item end
    end
  end
  if not found then return 'В ближайшие два месяца событий нет.' .. stale() end
  local when = day_name(found.day, today)
  if not found.allday then when = when .. ' в ' .. clock(found.sec) end
  return 'Следующее событие: ' .. when .. ', ' .. found.title .. '.' .. stale()
end

local function line_of(item)
  local time = 'весь день'
  if not item.allday then
    local fin = to_home(home_zone(), item.fin)
    time = item.since and 'идёт' or clock(item.sec)
    if item.fin - item.start > 60 and fin // DAY == item.day then time = time .. '–' .. clock(fin % DAY) end
  end
  local text = time .. ' ' .. item.title
  if item.place then text = text .. ' (' .. item.place .. ')' end
  return text
end

local function lines(items, from)
  local out, current = {}, nil
  for _, item in ipairs(items) do
    if item.day ~= current then
      current = item.day
      local y = civil(current)
      local head = WEEKDAY[weekday(current) + 1] .. ', ' .. date_name(current)
      if y ~= civil(from) then head = head .. ' ' .. y end
      out[#out + 1] = head .. ':'
    end
    out[#out + 1] = line_of(item)
  end
  return table.concat(out, '\n')
end

-- Основа слова без окончания, чтобы «стоматолога» находил «стоматолог».
local function stem(word)
  if word:find('%d') then return word end
  local n = utf8.len(word) or 0
  local drop = n >= 6 and 2 or n >= 4 and 1 or 0
  return cut(word, n - drop)
end

local function found_in(title, query)
  local have = jarvis.norm(title)
  local any = false
  for word in jarvis.norm(query):gmatch('%S+') do
    any = true
    if not have:find(stem(word), 1, true) then return false end
  end
  return any
end

local function parse_date(value)
  local y, m, d = tostring(value or ''):match('^(%d%d%d%d)-(%d%d?)-(%d%d?)$')
  if y then return days(tonumber(y), tonumber(m), tonumber(d)) end
end

local function tool(args)
  args = type(args) == 'table' and args or {}
  local problem = not_ready()
  if problem then return problem end
  local today = today_day()
  local y = civil(today)
  local head = 'Сегодня ' .. WEEKDAY[weekday(today) + 1] .. ', ' .. date_name(today) .. ' ' .. y .. '.'
  local from = parse_date(args.from) or today
  if from < today then from = today end
  local query = type(args.query) == 'string' and jarvis.norm(args.query) ~= '' and args.query or nil
  local count = math.tointeger(tonumber(args.days)) or (query and 365 or 1)
  count = math.max(1, math.min(count, query and 365 or 31))
  local wanted = query and function(title) return found_in(title, query) end
  local items = occurrences(from, from + count, wanted)
  if query then
    local picked = {}
    for i = 1, math.min(#items, 5) do picked[i] = items[i] end
    if #picked == 0 then return head .. ' В календаре не нашлось событий по запросу «' .. cut(query, 40) .. '».' .. stale() end
    return head .. '\n' .. lines(picked, today) .. stale()
  end
  if #items == 0 then return head .. ' За эти даты событий нет.' .. stale() end
  local total = #items
  while #items > 40 do table.remove(items) end
  local text = head .. '\n' .. lines(items, today)
  if total > #items then text = text .. '\nИ ещё событий: ' .. (total - #items) end
  return text .. stale()
end

local QUERIES = {}
do
  local function add(handler, ...)
    for _, text in ipairs({ ... }) do QUERIES[text] = handler end
  end
  for shift, day in ipairs({ 'сегодня', 'завтра', 'послезавтра' }) do
    local handler = function() return say_day(shift - 1) end
    add(handler, 'что у меня ' .. day, 'что у меня на ' .. day, 'что ' .. day .. ' в календаре',
      'что в календаре на ' .. day, 'что в календаре ' .. day, 'что у меня в календаре на ' .. day,
      'что у меня в календаре ' .. day, 'какие у меня планы на ' .. day, 'какие планы на ' .. day,
      'какие у меня ' .. day .. ' планы', 'мои планы на ' .. day, 'планы на ' .. day,
      'какие у меня ' .. day .. ' встречи', 'какие встречи ' .. day, 'какие у меня встречи на ' .. day,
      'расписание на ' .. day)
  end
  add(function() return say_day(0) end, 'что в календаре', 'что у меня в календаре')
  add(say_week, 'что у меня на неделе', 'что у меня на этой неделе', 'что в календаре на неделю',
    'что в календаре на неделе', 'какие у меня планы на неделю', 'планы на неделю', 'расписание на неделю')
  add(say_next, 'когда следующая встреча', 'когда у меня следующая встреча', 'какая следующая встреча',
    'когда следующее событие', 'какое следующее событие', 'что дальше по календарю', 'что следующее в календаре')
  add(function()
    if #sources() == 0 then return not_ready() end
    start_refresh(false)
    return 'Обновляю календарь.'
  end, 'обнови календарь')
end

local function command(text)
  local handler = QUERIES[text]
  if handler then return handler() end
  return nil
end

local SETUP = 'Вставьте в настройки секретную ссылку iCal. Google: настройки календаря, «Интеграция календаря», '
  .. '«Закрытый адрес в формате iCal». Outlook: «Общие календари», «Опубликовать», ссылка ICS. '
  .. 'iCloud: включите «Открытый календарь» и скопируйте ссылку.'

local function panel(req)
  if #sources() == 0 then return { message = SETUP } end
  if req.action == 'check' then
    if state.job then
      pcall(advance, state.job, 1000)
    else
      start_refresh(false, 1000)
    end
    if state.job then return { message = 'Календарь большой, ещё загружаю. Нажмите «Проверить» через минуту.' } end
    if state.error then return { message = cut('Не получилось: ' .. state.error .. '.', 500) } end
    return { message = cut('Всё работает. ' .. say_next(), 500) }
  end
  return { message = 'Неизвестное действие.' }
end

local function begin()
  state.generation = state.generation + 1
  state.job, state.updated, state.error, state.tried = nil, nil, nil, false
  cals = {}
  update_status()
  start_refresh(false)
end

return {
  init = function()
    jarvis.timers.every(REFRESH_MS, function()
      if not state.job then start_refresh(false) end
    end)
    begin()
  end,
  configure = begin,
  command = command,
  panel_action = panel,
  tools = {{
    name = 'calendar_events',
    description = 'Календарь пользователя (только чтение): встречи, планы, дни рождения, расписание. '
      .. 'from и days задают даты; query ищет по названию среди будущих событий («когда стоматолог»). '
      .. 'Добавлять и менять события этот инструмент не умеет.',
    parameters = {
      type = 'object',
      properties = {
        from = { type = 'string', description = 'Первый день, ГГГГ-ММ-ДД. По умолчанию сегодня.' },
        days = { type = 'integer', description = 'Сколько дней показать, 1–31. По умолчанию 1.' },
        query = { type = 'string', description = 'Слова из названия события, если ищут конкретное.' },
      },
    },
    handler = tool,
  }},
}
