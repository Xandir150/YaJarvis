-- Список покупок: голосом, из карточки плагина в панели и сообщением в Telegram.
local MAX_ITEMS = 100
local MAX_LEN = 60

local function load(key)
  local list = jarvis.store.get(key)
  return type(list) == 'table' and list or {}
end

-- Первые n знаков строки (не байт).
local function cut(s, n)
  local len = utf8.len(s)
  if not len or len <= n then return s end
  return s:sub(1, utf8.offset(s, n + 1) - 1)
end

local function clean(s)
  if type(s) ~= 'string' or not utf8.len(s) then return nil end
  s = s:gsub('%c', ' '):gsub(' +', ' '):gsub('^ ', ''):gsub(' $', '')
  s = cut(s, MAX_LEN):gsub(' $', '')
  if jarvis.norm(s) == '' then return nil end
  return s
end

-- В карточке только счётчик: сам список открывается кнопкой «Показать».
local function summary(items)
  local n = #items
  if n == 0 then return 'Список пуст' end
  local word = 'позиций'
  if n % 10 == 1 and n % 100 ~= 11 then
    word = 'позиция'
  elseif n % 10 >= 2 and n % 10 <= 4 and (n % 100 < 12 or n % 100 > 14) then
    word = 'позиции'
  end
  return 'В списке ' .. n .. ' ' .. word
end

local function save(items)
  if #items == 0 then
    jarvis.store.set('items', nil)
  else
    jarvis.store.set('items', items)
  end
  jarvis.status(summary(items))
end

local function find(items, name)
  local key = jarvis.norm(name)
  for i, item in ipairs(items) do
    if jarvis.norm(item) == key then return i end
  end
end

-- Основа слова без окончания: «молока» и «молоко» считаются одним.
local function stem(word)
  local n = utf8.len(word)
  local drop = n >= 6 and 2 or n >= 4 and 1 or 0
  return cut(word, n - drop)
end

local function stems(s)
  local out = {}
  for word in jarvis.norm(s):gmatch('%S+') do out[stem(word)] = true end
  return out
end

-- Номера позиций, подходящих под название: сначала точное совпадение, потом по основам слов.
local function matches(items, name)
  local exact = find(items, name)
  if exact then return { exact } end
  local want, out = stems(name), {}
  if next(want) == nil then return out end
  for i, item in ipairs(items) do
    local have, all = stems(item), true
    for s in pairs(want) do
      if not have[s] then all = false end
    end
    if all then out[#out + 1] = i end
  end
  return out
end

local function add(names)
  local items, added, known, full = load('items'), {}, {}, false
  for _, raw in ipairs(names) do
    local name = clean(raw)
    if name then
      if find(items, name) then
        known[#known + 1] = name
      elseif #items >= MAX_ITEMS then
        full = true
      else
        items[#items + 1] = name
        added[#added + 1] = name
      end
    end
  end
  save(items)
  local out = {}
  if #added > 0 then out[#out + 1] = 'Добавил в список: ' .. table.concat(added, ', ') .. '.' end
  if #known > 0 then out[#out + 1] = 'Уже в списке: ' .. table.concat(known, ', ') .. '.' end
  if full then out[#out + 1] = 'Список полон, в нём уже ' .. MAX_ITEMS .. ' позиций.' end
  if #out == 0 then return 'Не понял, что добавить.' end
  return table.concat(out, ' ')
end

local function remove(names)
  local items, gone, missing, many = load('items'), {}, {}, {}
  for _, raw in ipairs(names) do
    local name = clean(raw)
    if name then
      local found = matches(items, name)
      if #found == 1 then
        gone[#gone + 1] = table.remove(items, found[1])
      elseif #found == 0 then
        missing[#missing + 1] = name
      else
        for _, i in ipairs(found) do many[#many + 1] = items[i] end
      end
    end
  end
  save(items)
  local out = {}
  if #gone > 0 then out[#out + 1] = 'Вычеркнул: ' .. table.concat(gone, ', ') .. '.' end
  if #missing > 0 then out[#out + 1] = 'Нет в списке: ' .. table.concat(missing, ', ') .. '.' end
  if #many > 0 then out[#out + 1] = 'Есть несколько похожих: ' .. table.concat(many, ', ') .. '. Что вычеркнуть?' end
  if #out == 0 then return 'Не понял, что вычеркнуть.' end
  return table.concat(out, ' ')
end

local function read()
  local items = load('items')
  if #items == 0 then return 'Список покупок пуст.' end
  return 'В списке покупок: ' .. table.concat(items, ', ') .. '.'
end

-- Очищенный список запоминается, чтобы его можно было вернуть.
local function clear()
  local items = load('items')
  if #items == 0 then return 'Список покупок и так пуст.' end
  jarvis.store.set('cleared', items)
  save({})
  return 'Очистил список покупок.'
end

local function restore()
  local old = load('cleared')
  if #old == 0 then return 'Возвращать нечего.' end
  local items = load('items')
  for _, name in ipairs(old) do
    if not find(items, name) and #items < MAX_ITEMS then items[#items + 1] = name end
  end
  save(items)
  jarvis.store.set('cleared', nil)
  return 'Вернул список покупок.'
end

-- Отправка через официальный плагин Telegram, если он стоит и настроен.
local function send()
  local items = load('items')
  if #items == 0 then return 'Список покупок пуст, отправлять нечего.' end
  local text = 'Список покупок:\n• ' .. table.concat(items, '\n• ')
  local reply = jarvis.plugins.call('telegram', 'telegram_send', { text = text }, { timeout_ms = 15000 })
  if reply.ok then return tostring(reply.result) end
  if reply.code == 'not_found' then
    return 'Чтобы присылать список на телефон, установите и настройте плагин Telegram-бот.'
  end
  return 'Не удалось отправить список в Telegram.'
end

local QUERIES = {
  ['что купить'] = read,
  ['что нам купить'] = read,
  ['что надо купить'] = read,
  ['что нужно купить'] = read,
  ['что в списке покупок'] = read,
  ['что у нас в списке покупок'] = read,
  ['список покупок'] = read,
  ['прочитай список покупок'] = read,
  ['зачитай список покупок'] = read,
  ['покажи список покупок'] = read,
  ['очисти список покупок'] = clear,
  ['удали список покупок'] = clear,
  ['верни список покупок'] = restore,
  ['отправь список покупок'] = send,
  ['отправь список покупок в телеграм'] = send,
  ['отправь список покупок в telegram'] = send,
  ['отправь список покупок на телефон'] = send,
  ['отправь мне список покупок'] = send,
  ['пришли список покупок'] = send,
  ['пришли список покупок в телеграм'] = send,
  ['пришли список покупок на телефон'] = send,
  ['пришли мне список покупок'] = send,
  ['скинь список покупок'] = send,
  ['скинь мне список покупок'] = send,
}

local ADD = {
  '^добавь (.+) в список покупок$',
  '^добавь в список покупок (.+)$',
  '^запиши (.+) в список покупок$',
  '^запиши в список покупок (.+)$',
  '^добавь (.+) в покупки$',
  '^добавь в покупки (.+)$',
}

local REMOVE = {
  '^вычеркни (.+) из списка покупок$',
  '^вычеркни из списка покупок (.+)$',
  '^убери (.+) из списка покупок$',
  '^убери из списка покупок (.+)$',
  '^удали (.+) из списка покупок$',
  '^удали из списка покупок (.+)$',
  '^вычеркни (.+) из списка$',
  '^вычеркни (.+)$',
}

local function capture(patterns, text)
  for _, pattern in ipairs(patterns) do
    local found = text:match(pattern)
    if found then return found end
  end
end

-- Быстрые фразы без ИИ. Всё неоднозначное (несколько товаров подряд без запятых,
-- незнакомое название) возвращает nil: разберёт ассистент через shopping_list.
local function command(text)
  local query = QUERIES[text]
  if query then return query() end
  local name = capture(ADD, text)
  if name then
    if name:find(' ') then return nil end
    return add({ name })
  end
  name = capture(REMOVE, text)
  if name and #matches(load('items'), name) == 1 then return remove({ name }) end
  return nil
end

local function names_of(value)
  if type(value) == 'table' then return value end
  local out = {}
  if type(value) == 'string' then
    for part in value:gmatch('[^,;\n]+') do out[#out + 1] = part end
  end
  return out
end

local function tool(args)
  args = type(args) == 'table' and args or {}
  local action = args.action
  if action == 'add' then return add(names_of(args.items)) end
  if action == 'remove' then return remove(names_of(args.items)) end
  if action == 'list' then return read() end
  if action == 'clear' then return clear() end
  if action == 'restore' then return restore() end
  if action == 'send' then return send() end
  return 'Неизвестное действие со списком покупок.'
end

-- Панель склеивает переносы строк, поэтому позиции разделены точками.
local function shown(items)
  if #items == 0 then return 'Список покупок пуст.' end
  local text = table.concat(items, ' · ')
  if utf8.len(text) > 500 then
    local tail = '… всего позиций: ' .. #items
    text = cut(text, 500 - utf8.len(tail)) .. tail
  end
  return text
end

local function panel(req)
  if req.action == 'show' then return { message = shown(load('items')) } end
  if req.action == 'send' then return { message = cut(send(), 500) } end
  if req.action == 'add' then
    if req.step == '' then
      return { prompt = { step = 'items', type = 'text', label = 'Что купить (можно несколько через запятую)' } }
    end
    return { message = cut(add(names_of(req.value)), 500) }
  end
  if req.action == 'remove' then
    local message
    if req.step ~= '' then message = cut(remove({ req.value }), 500) end
    local items = load('items')
    if #items == 0 then return { message = message or 'Список покупок пуст.' } end
    -- Выбор остаётся открытым: в магазине вычёркивают подряд.
    local options = {}
    for i, item in ipairs(items) do options[i] = { value = item, label = item } end
    return { message = message, prompt = { step = 'item', type = 'select', label = 'Что вычеркнуть', options = options } }
  end
  if req.action == 'clear' then
    if req.step == '' then
      return { prompt = { step = 'confirm', type = 'select', label = 'Очистить весь список?',
        options = { { value = 'no', label = 'Нет, оставить' }, { value = 'yes', label = 'Да, очистить' } } } }
    end
    if req.value == 'yes' then return { message = clear() } end
    return { message = 'Список не тронут.' }
  end
  return { message = 'Неизвестное действие.' }
end

return {
  init = function() jarvis.status(summary(load('items'))) end,
  command = command,
  panel_action = panel,
  tools = {{
    name = 'shopping_list',
    description = 'Домашний список покупок. Используй, когда просят что-то купить, добавить в покупки, '
      .. 'вычеркнуть купленное («купил хлеб»), узнать, что купить, или прислать список на телефон. '
      .. 'Если названо несколько товаров, передай каждый отдельным элементом items в именительном падеже.',
    parameters = {
      type = 'object',
      properties = {
        action = { type = 'string', enum = { 'add', 'remove', 'list', 'clear', 'restore', 'send' },
          description = 'add: добавить; remove: вычеркнуть; list: прочитать; clear: очистить весь список, '
            .. 'только по прямой просьбе; restore: вернуть очищенный; send: прислать в Telegram' },
        items = { type = 'array', items = { type = 'string' }, description = 'Товары для add и remove' },
      },
      required = { 'action' },
    },
    handler = tool,
  }},
}
