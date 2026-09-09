# General UI
app-title = Плеер SomaFM
app-description = Плеер soma.fm на Rust

# Main UI
stations = Станции
history = История
loading = Загрузка
loading-stations = Загрузка станций...
no-station-selected = Станция не выбрана
volume = Громкость
playback-time = Время воспроизведения

# Station info
station-id = ID
station-title = Название
station-genre = Жанр
station-dj = Диджей

# Playback states
playing = Воспроизведение
paused = Пауза
stopped = Остановлено

# Controls
controls-quit = Выход
controls-play = Играть
controls-stop = Стоп
controls-start = Старт
controls-pause = Пауза
controls-volume = Громкость
controls-help = Помощь

# Messages
connecting-to-stream = Подключение к потоку...
playback-started = Воспроизведение начато
playback-error = Ошибка воспроизведения: {$error}
starting-playback = Начинаем воспроизведение {$station}
failed-playback = Не удалось начать воспроизведение
failed-audio-sink = Не удалось получить доступ к аудиоустройству
failed-decoder-construction = Не удалось создать аудио декодер: {$error}
stream-from = Инициализация потока из: {$url}
got-response = Получен ответ, запуск потока...
bit-rate = Битрейт: {$rate}кбит/с
udp-starting = Запуск UDP-слушателя на порту {$port}
udp-error = Ошибка UDP: {$error}
station-not-found = Станция с ID не найдена: {$id}
auto-playing = Автоматическое воспроизведение станции: {$id}
underrun-detected = Аудио буфер пуст, перезапуск воспроизведения...

# Help screen
help-title = О somars
help-keyboard = Управление с клавиатуры
help-enter = Воспроизвести выбранную станцию
help-space = Остановить/Начать воспроизведение
help-volume = Регулировка громкости
help-arrows = Навигация по станциям
help-quit = Выйти из приложения
help-toggle-help = Показать/скрыть эту справку
help-cli = Аргументы командной строки
help-log-level = Уровень логирования (1=минимальный, 2=подробный)
help-station = Автоматически воспроизводить станцию при запуске
help-listen = Включить UDP-управление
help-port = Установить UDP-порт (по умолчанию: 8069)
help-show-help = Показать справку по командной строке
help-version = Показать информацию о версии
help-broadcast = Отправить UDP-команду в сеть и выйти
help-locale = Установить язык (en, ru)
help-close = Нажмите ? чтобы закрыть эту справку
help-homepage = Домашняя страница:
stream-unavailable = Нет доступного потока для {$station}: формат {$format}, максимум {$bitrate} кбит/с (0 = без лимита). Проверьте настройки потока или повторите после перезапуска.

about-description = Терминальный плеер независимого радио SomaFM, которое поддерживают слушатели.
about-scrobbling = Скробблинг
about-disabled = Не включён
about-configured = Настроен
about-stream = Текущий стрим
about-unknown-bitrate = битрейт неизвестен
about-channels = кан.
about-scroll = PgUp/PgDn · Esc
about-status = Статус
about-station = Станция
about-format = Формат
about-bitrate = Битрейт
about-audio = Аудио
