// The page is written in English; the other five languages are looked up by the English text.

(() => {
  const LANGS = { en: "English", tr: "Türkçe", es: "Español", ru: "Русский", zh: "中文", ja: "日本語" };
  const ORDER = ["tr", "es", "ru", "zh", "ja"];
  const T = {
    "Building independent tooling.": ["Bağımsız araçlar geliştiriyoruz.", "Creando herramientas independientes.", "Создаём независимые инструменты.", "构建独立的工具。", "独立したツールをつくる。"],
    "Software written in Rust that runs on your own computer: AI, databases, media, networking, Git, containers and apps. No service you have to depend on.": ["Kendi bilgisayarında çalışan, Rust ile yazılmış yazılımlar: yapay zekâ, veritabanı, medya, ağ, Git, konteyner ve uygulamalar. Bağımlı olman gereken bir servis yok.", "Software escrito en Rust que se ejecuta en tu propio equipo: IA, bases de datos, multimedia, redes, Git, contenedores y aplicaciones. Sin ningún servicio del que depender.", "Программы на Rust, которые работают на вашем компьютере: ИИ, базы данных, медиа, сеть, Git, контейнеры и приложения. Никаких сервисов, от которых нужно зависеть.", "用 Rust 编写、运行在你自己电脑上的软件：AI、数据库、媒体、网络、Git、容器和应用。无需依赖任何服务。", "あなたのコンピューターで動く Rust 製ソフトウェア：AI、データベース、メディア、ネットワーク、Git、コンテナー、アプリ。依存しなければならないサービスはありません。"],
    "A SQL database in one file, with a console, a REST API and an MCP server.": ["Tek dosyalık SQL veritabanı; konsol, REST API ve MCP sunucusuyla.", "Una base de datos SQL en un solo archivo, con consola, API REST y servidor MCP.", "SQL-база в одном файле с консолью, REST API и MCP-сервером.", "单文件 SQL 数据库，带控制台、REST API 和 MCP 服务器。", "1 ファイルの SQL データベース。コンソール、REST API、MCP サーバー付き。"],
    "Containers and sandboxes without a daemon and without root.": ["Arka plan servisi ve root gerektirmeyen konteynerler ve korumalı alanlar.", "Contenedores y sandboxes sin demonio y sin root.", "Контейнеры и песочницы без демона и без root.", "无需守护进程和 root 的容器与沙箱。", "デーモンも root も不要なコンテナーとサンドボックス。"],
    "Code intelligence for agents, from the command line or over MCP.": ["Ajanlar için kod zekâsı; komut satırından ya da MCP üzerinden.", "Inteligencia de código para agentes, desde la línea de comandos o por MCP.", "Анализ кода для агентов из командной строки или по MCP.", "面向智能体的代码理解，可用命令行或 MCP。", "エージェント向けのコード解析。コマンドラインでも MCP でも。"],
    "A code editor with its own text engine and language support built in.": ["Kendi metin motoru ve yerleşik dil desteği olan bir kod editörü.", "Un editor de código con motor de texto propio y soporte de lenguajes integrado.", "Редактор кода со своим текстовым движком и встроенной поддержкой языков.", "自带文本引擎、内置语言支持的代码编辑器。", "独自のテキストエンジンと言語サポートを内蔵したコードエディター。"],
    "Photo, vector, video, audio, 3D, design and office apps.": ["Fotoğraf, vektör, video, ses, 3B, tasarım ve ofis uygulamaları.", "Apps de foto, vector, vídeo, audio, 3D, diseño y ofimática.", "Приложения для фото, вектора, видео, аудио, 3D, дизайна и офиса.", "照片、矢量、视频、音频、3D、设计与办公应用。", "写真、ベクター、動画、音声、3D、デザイン、オフィスのアプリ。"],
    "Interface preview, unsigned .ipa to sideload.": ["Arayüz önizlemesi, elle yüklenecek imzasız .ipa.", "Vista previa de la interfaz, .ipa sin firmar para instalar manualmente.", "Предпросмотр интерфейса, неподписанный .ipa для ручной установки.", "界面预览版，未签名的 .ipa，需自行侧载。", "インターフェースのプレビュー版。未署名の .ipa をサイドロードします。"],
    "Build": ["Derle", "Compilar", "Сборка", "构建", "ビルド"],
    "Build it yourself": ["Kendin derle", "Compílalo tú mismo", "Соберите сами", "自己构建", "自分でビルドする"],
    "You need Git, Rust 1.90 or newer, Node.js 20 or newer and your system's web view.": ["Git, Rust 1.90 veya üstü, Node.js 20 veya üstü ve sisteminin web görünümü gerekir.", "Necesitas Git, Rust 1.90 o posterior, Node.js 20 o posterior y la vista web de tu sistema.", "Нужны Git, Rust 1.90 или новее, Node.js 20 или новее и веб-компонент вашей системы.", "需要 Git、Rust 1.90 或更新版本、Node.js 20 或更新版本以及系统的 Web 视图。", "Git、Rust 1.90 以降、Node.js 20 以降、システムの Web ビューが必要です。"],
    "Read the build notes": ["Derleme notlarını oku", "Leer las notas de compilación", "Читать инструкции по сборке", "阅读构建说明", "ビルド手順を読む"],
    "Community": ["Topluluk", "Comunidad", "Сообщество", "社区", "コミュニティ"],
    "Downloads": ["İndirmeler", "Descargas", "Загрузки", "下载", "ダウンロード"],
    "Download for Windows": ["Windows için indir", "Descargar para Windows", "Скачать для Windows", "下载 Windows 版", "Windows版をダウンロード"],
    "Download for macOS": ["macOS için indir", "Descargar para macOS", "Скачать для macOS", "下载 macOS 版", "macOS版をダウンロード"],
    "Download for Linux": ["Linux için indir", "Descargar para Linux", "Скачать для Linux", "下载 Linux 版", "Linux版をダウンロード"],
    "Installer, .exe or .msi, Intel, AMD and ARM.": ["Kurulum dosyası, .exe veya .msi; Intel, AMD ve ARM.", "Instalador .exe o .msi, Intel, AMD y ARM.", "Установщик .exe или .msi, Intel, AMD и ARM.", "安装程序，.exe 或 .msi，支持 Intel、AMD 和 ARM。", "インストーラー（.exe / .msi）。Intel、AMD、ARM対応。"],
    "Disk image, .dmg, Apple silicon and Intel.": ["Disk görüntüsü, .dmg; Apple silicon ve Intel.", "Imagen de disco .dmg, Apple silicon e Intel.", "Образ диска .dmg, Apple silicon и Intel.", "磁盘映像 .dmg，支持 Apple 芯片和 Intel。", "ディスクイメージ（.dmg）。AppleシリコンとIntel対応。"],
    "AppImage, .deb or .rpm, x86-64 and ARM64.": ["AppImage, .deb veya .rpm; x86-64 ve ARM64.", "AppImage, .deb o .rpm, x86-64 y ARM64.", "AppImage, .deb или .rpm, x86-64 и ARM64.", "AppImage、.deb 或 .rpm，支持 x86-64 和 ARM64。", "AppImage、.deb、.rpm。x86-64とARM64対応。"],
    "BSD and more": ["BSD ve diğerleri", "BSD y más", "BSD и другие", "BSD 及更多", "BSDほか"],
    "Command line for FreeBSD, NetBSD, OpenBSD, RISC-V, 32-bit ARM and x86.": ["FreeBSD, NetBSD, OpenBSD, RISC-V, 32 bit ARM ve x86 için komut satırı.", "Línea de órdenes para FreeBSD, NetBSD, OpenBSD, RISC-V, ARM y x86 de 32 bits.", "Командная строка для FreeBSD, NetBSD, OpenBSD, RISC-V, 32-битных ARM и x86.", "适用于 FreeBSD、NetBSD、OpenBSD、RISC-V、32 位 ARM 和 x86 的命令行版。", "FreeBSD、NetBSD、OpenBSD、RISC-V、32ビットARM・x86向けコマンドライン版。"],
    "Download the command line": ["Komut satırını indir", "Descargar la línea de órdenes", "Скачать командную строку", "下载命令行版", "コマンドライン版をダウンロード"],
    "Arduino and boards": ["Arduino ve kartlar", "Arduino y placas", "Arduino и платы", "Arduino 与开发板", "Arduinoと各種ボード"],
    "Hashing and signatures as a library, no operating system needed.": ["Özet ve imza işlemleri kütüphane olarak; işletim sistemi gerekmez.", "Resúmenes y firmas como biblioteca, sin sistema operativo.", "Хеши и подписи в виде библиотеки, без операционной системы.", "哈希与签名库，无需操作系统。", "ハッシュと署名のライブラリ。OSは不要。"],
    "Download the library": ["Kütüphaneyi indir", "Descargar la biblioteca", "Скачать библиотеку", "下载库", "ライブラリをダウンロード"],
    "Beta builds, free and open source.": ["Beta sürümler, ücretsiz ve açık kaynak.", "Versiones beta, gratis y de código abierto.", "Бета-версии, бесплатно и с открытым кодом.", "测试版，免费开源。", "ベータ版、無料のオープンソース。"],
    "Download for Android": ["Android için indir", "Descargar para Android", "Скачать для Android", "下载 Android 版", "Android版をダウンロード"],
    "Download for iPhone": ["iPhone için indir", "Descargar para iPhone", "Скачать для iPhone", "下载 iPhone 版", "iPhone版をダウンロード"],
    "Download for iPad": ["iPad için indir", "Descargar para iPad", "Скачать для iPad", "下载 iPad 版", "iPad版をダウンロード"],
    "Local models on your phone. .apk, 64-bit ARM.": ["Yerel modeller telefonunda. .apk, 64 bit ARM.", "Modelos locales en tu teléfono. .apk, ARM de 64 bits.", "Локальные модели на телефоне. .apk, 64-бит ARM.", "在手机上运行本地模型。.apk，64 位 ARM。", "スマホでローカルモデル。.apk、64ビットARM。"],
    "Local models on your phone. Unsigned .ipa to sideload.": ["Yerel modeller telefonunda. Elle yüklenen imzasız .ipa.", "Modelos locales en tu teléfono. .ipa sin firmar para instalar manualmente.", "Локальные модели на телефоне. Неподписанный .ipa для ручной установки.", "在手机上运行本地模型。需自行侧载的未签名 .ipa。", "スマホでローカルモデル。サイドロード用の未署名 .ipa。"],
    "Skip to content": ["İçeriğe geç", "Saltar al contenido", "Перейти к содержимому", "跳到正文", "本文へ移動"],
    "Talk to local models": ["Yerel modellerle konuş", "Habla con modelos locales", "Общайтесь с локальными моделями", "与本地模型对话", "ローカルモデルと会話"],
    "Write and run code": ["Kod yaz ve çalıştır", "Escribe y ejecuta código", "Пишите и запускайте код", "编写并运行代码", "コードを書いて実行"],
    "Photo, video and design": ["Fotoğraf, video ve tasarım", "Foto, vídeo y diseño", "Фото, видео и дизайн", "图片、视频与设计", "写真・動画・デザイン"],
    "Commits and branches": ["Commit'ler ve dallar", "Commits y ramas", "Коммиты и ветки", "提交与分支", "コミットとブランチ"],
    "Isolated sandboxes": ["Yalıtılmış sandbox'lar", "Entornos aislados", "Изолированные песочницы", "隔离沙箱", "隔離されたサンドボックス"],
    "Tools for your agents": ["Ajanların için araçlar", "Herramientas para tus agentes", "Инструменты для ваших агентов", "供代理使用的工具", "エージェント向けツール"],
    "Each of these is part of Cascade and built in the same way, from the ground up.": ["Her biri Cascade'in parçası ve aynı şekilde, sıfırdan yazıldı.", "Cada una es parte de Cascade y está hecha igual, desde cero.", "Каждый из них — часть Cascade и написан так же, с нуля.", "它们都是 Cascade 的一部分，同样从零开始构建。", "どれも Cascade の一部で、同じようにゼロから作られています。"],
    "Built from the ground up.": ["Sıfırdan yazıldı.", "Construido desde cero.", "Построено с нуля.", "从零开始构建。", "ゼロから自作。"],
    "System integrations": ["Sistem entegrasyonları", "Integraciones del sistema", "Интеграция с системой", "系统集成", "システム連携"],
    "Questions": ["Sorular", "Preguntas", "Вопросы", "常见问题", "よくある質問"],
    "Runs and speaks": ["Çalıştırdığı ve konuştuğu biçimler", "Ejecuta y habla", "Поддерживает", "支持", "対応"],
    "Get started in three steps": ["Üç adımda başla", "Empieza en tres pasos", "Начните за три шага", "三步开始", "3 ステップで開始"],
    "One workspace,": ["Tek çalışma alanı,", "Un espacio de trabajo,", "Одно рабочее место,", "一个工作区，", "ひとつのワークスペースに、"],
    "many tools.": ["çok araç.", "muchas herramientas.", "много инструментов.", "多种工具。", "たくさんのツール。"],
    "Or ask from your terminal": ["Ya da terminalinden sor", "O pregunta desde tu terminal", "Или спросите из терминала", "也可以在终端里提问", "ターミナルからも質問できます"],
    "Explain how a hash table works": ["Hash tablosu nasıl çalışır, anlat", "Explica cómo funciona una tabla hash", "Объясни, как работает хеш-таблица", "解释哈希表的工作原理", "ハッシュテーブルの仕組みを説明して"],
    "Write a Rust function that reverses a list": ["Listeyi ters çeviren bir Rust fonksiyonu yaz", "Escribe una función en Rust que invierta una lista", "Напиши на Rust функцию, переворачивающую список", "写一个反转列表的 Rust 函数", "リストを逆順にする Rust の関数を書いて"],
    "Summarize this file for me": ["Bu dosyayı özetle", "Resúmeme este archivo", "Кратко перескажи этот файл", "帮我总结这个文件", "このファイルを要約して"],
    "Fix the failing test in this folder": ["Bu klasördeki kırık testi düzelt", "Arregla la prueba que falla en esta carpeta", "Исправь падающий тест в этой папке", "修复这个文件夹里失败的测试", "このフォルダーの失敗するテストを直して"],
    "Add a discount option to the cart": ["Sepete indirim seçeneği ekle", "Añade un descuento al carrito", "Добавь в корзину скидку", "给购物车加上折扣选项", "カートに割引オプションを追加して"],
    "What changed since yesterday?": ["Dünden beri ne değişti?", "¿Qué cambió desde ayer?", "Что изменилось со вчера?", "从昨天起有什么变化？", "昨日から何が変わった？"],
    "writing hello.txt": ["hello.txt yazılıyor", "escribiendo hello.txt", "пишет hello.txt", "正在写入 hello.txt", "hello.txt を書き込み中"],
    "Is it free?": ["Ücretsiz mi?", "¿Es gratis?", "Это бесплатно?", "免费吗？", "無料ですか？"],
    "Yes. My own code is under the BSD 3-Clause license.": ["Evet. Kendi kodumuz BSD 3-Clause lisanslı.", "Sí. Nuestro código usa la licencia BSD 3-Clause.", "Да. Наш код распространяется по лицензии BSD 3-Clause.", "是的。我们自己的代码采用 BSD 3-Clause 许可证。", "はい。自作コードは BSD 3-Clause ライセンスです。"],
    "Does my data leave my computer?": ["Verilerim bilgisayarımdan çıkıyor mu?", "¿Mis datos salen de mi equipo?", "Уходят ли мои данные с компьютера?", "我的数据会离开电脑吗？", "データは端末の外に出ますか？"],
    "With a local model, no. If you connect a provider model, your messages go to that provider.": ["Yerel modelde hayır. Bir sağlayıcı modeli bağlarsan mesajların o sağlayıcıya gider.", "Con un modelo local, no. Si conectas un modelo de un proveedor, tus mensajes van a ese proveedor.", "С локальной моделью — нет. Если подключить модель провайдера, сообщения уходят ему.", "使用本地模型不会。连接服务商模型时，消息会发给该服务商。", "ローカルモデルなら出ません。プロバイダーのモデルを使うと、メッセージはそのプロバイダーに送られます。"],
    "Is it finished?": ["Bitti mi?", "¿Está terminado?", "Всё готово?", "完成了吗？", "完成していますか？"],
    "No. This is a beta preview, so expect rough edges.": ["Hayır. Bu bir beta önizleme, pürüzler çıkabilir.", "No. Es una versión beta, puede haber fallos.", "Нет. Это бета-версия, возможны шероховатости.", "还没有。这是测试版，可能有不完善之处。", "いいえ。ベータ版のため粗い部分があります。"],
    "Do I need to install anything?": ["Bir şey kurmam gerekiyor mu?", "¿Tengo que instalar algo?", "Нужно что-то устанавливать?", "需要安装什么吗？", "インストールは必要ですか？"],
    "Not to try it: the browser build runs here. Agents, terminals and training need the desktop app.": ["Denemek için hayır: tarayıcı sürümü burada çalışır. Ajanlar, terminaller ve eğitim için masaüstü uygulaması gerekir.", "Para probar, no: la versión web funciona aquí. Los agentes, terminales y el entrenamiento necesitan la app de escritorio.", "Чтобы попробовать — нет: веб-версия работает здесь. Для агентов, терминалов и обучения нужно настольное приложение.", "试用无需安装：浏览器版本就在这里运行。代理、终端和训练需要桌面应用。", "試すだけなら不要です。ブラウザ版がここで動きます。エージェント、ターミナル、学習にはデスクトップアプリが必要です。"],
    "See you on": ["Görüşürüz,", "Nos vemos en", "Увидимся на", "相见于", "また会いましょう、"],
    "your": ["kendi", "tu", "вашем", "你的", "あなたの"],
    "machine": ["makinende", "equipo", "компьютере", "电脑上", "マシンで"],
    "Apps": ["Uygulamalar", "Apps", "Приложения", "应用", "アプリ"],
    "Try it": ["Dene", "Pruébalo", "Попробовать", "试用", "試す"],
    "What is inside": ["İçinde ne var", "Qué incluye", "Что внутри", "内部组成", "中身"],
    "Open in browser": ["Tarayıcıda aç", "Abrir en el navegador", "Открыть в браузере", "在浏览器中打开", "ブラウザで開く"],
    "Try the WebAssembly build": ["WebAssembly sürümünü dene", "Prueba la versión WebAssembly", "Попробовать сборку WebAssembly", "试用 WebAssembly 版本", "WebAssembly版を試す"],
    "See the apps": ["Uygulamaları gör", "Ver las apps", "Посмотреть приложения", "查看应用", "アプリを見る"],
    "Chat": ["Sohbet", "Chat", "Чат", "对话", "チャット"],
    "Work": ["Çalışma", "Trabajo", "Работа", "工作", "作業"],
    "New chat": ["Yeni sohbet", "Nuevo chat", "Новый чат", "新对话", "新しいチャット"],
    "Search": ["Ara", "Buscar", "Поиск", "搜索", "検索"],
    "Model hub": ["Model merkezi", "Centro de modelos", "Хаб моделей", "模型中心", "モデルハブ"],
    "Library": ["Kitaplık", "Biblioteca", "Библиотека", "资料库", "ライブラリ"],
    "Meet Cascade": ["Cascade ile tanış", "Conoce Cascade", "Знакомьтесь: Cascade", "认识 Cascade", "Cascadeの紹介"],
    "Could you introduce yourself?": ["Kendini tanıtır mısın?", "¿Puedes presentarte?", "Расскажи о себе", "介绍一下你自己？", "自己紹介してください"],
    "I am Cascade, a workspace that runs on your own computer. I can help with:": ["Ben Cascade, kendi bilgisayarında çalışan bir çalışma alanıyım. Şunlarda yardımcı olurum:", "Soy Cascade, un espacio de trabajo que funciona en tu equipo. Puedo ayudar con:", "Я Cascade, рабочее пространство на вашем компьютере. Я помогаю с:", "我是 Cascade，一个运行在你自己电脑上的工作区。我可以帮你：", "私はCascade、あなたのPCで動くワークスペースです。できること："],
    "Everyday work with documents and data": ["Belge ve verilerle günlük işler", "Trabajo diario con documentos y datos", "Повседневной работой с документами и данными", "处理日常文档和数据", "文書やデータの日常業務"],
    "Coding: fix bugs, build features, run tests": ["Kodlama: hata düzeltme, özellik ekleme, test çalıştırma", "Código: corregir errores, crear funciones, ejecutar pruebas", "Кодом: исправлять ошибки, добавлять функции, запускать тесты", "编程：修复错误、开发功能、运行测试", "コード：バグ修正、機能追加、テスト実行"],
    "Research with sources": ["Kaynaklı araştırma", "Investigación con fuentes", "Исследованиями с источниками", "带来源的研究", "出典付きの調査"],
    "Images, video, audio and 3D": ["Görsel, video, ses ve 3D", "Imágenes, vídeo, audio y 3D", "Изображениями, видео, звуком и 3D", "图像、视频、音频和 3D", "画像、動画、音声、3D"],
    "Ask anything, / commands, @ files": ["Bir şey sor, / komutlar, @ dosyalar", "Pregunta, / comandos, @ archivos", "Спросите, / команды, @ файлы", "随便问，/ 命令，@ 文件", "何でも質問、/ コマンド、@ ファイル"],
    "Local model": ["Yerel model", "Modelo local", "Локальная модель", "本地模型", "ローカルモデル"],
    "Expanding capabilities.": ["Genişleyen yetenekler.", "Capacidades en expansión.", "Больше возможностей.", "能力不断扩展。", "広がる機能。"],
    "Work on your terms.": ["Kendi kurallarınla çalış.", "Trabaja a tu manera.", "Работайте по своим правилам.", "按你的方式工作。", "自分のやり方で。"],
    "Each of these opens right here, with nothing to install.": ["Hepsi kurulum olmadan burada açılır.", "Cada una se abre aquí, sin instalar nada.", "Всё открывается прямо здесь, без установки.", "每一个都能直接打开，无需安装。", "どれもインストール不要でここで開きます。"],
    "Chat, desktop or terminal": ["Sohbet: masaüstü ya da terminal", "Chat: escritorio o terminal", "Чат: окно или терминал", "对话：桌面或终端", "チャット：デスクトップかターミナル"],
    "The desktop interface, with a command line view of the same chats one click away.": ["Masaüstü arayüzü; aynı sohbetlerin komut satırı görünümü bir tık ötede.", "La interfaz de escritorio, con la vista de terminal de los mismos chats a un clic.", "Интерфейс приложения и вид командной строки тех же чатов в один клик.", "桌面界面，一键切换到同一对话的命令行视图。", "デスクトップ画面と、同じ会話のコマンドライン表示をワンクリックで。"],
    "Open Chat": ["Sohbeti aç", "Abrir Chat", "Открыть чат", "打开对话", "チャットを開く"],
    "The editor, with a project that is saved in your browser.": ["Projesi tarayıcında kaydedilen editör.", "El editor, con un proyecto guardado en tu navegador.", "Редактор с проектом, который сохраняется в браузере.", "编辑器，项目保存在浏览器中。", "プロジェクトがブラウザに保存されるエディタ。"],
    "Open IDE": ["IDE'yi aç", "Abrir IDE", "Открыть IDE", "打开 IDE", "IDEを開く"],
    "Photo, vector, video, audio, 3D, design and office in one window.": ["Fotoğraf, vektör, video, ses, 3D, tasarım ve ofis tek pencerede.", "Foto, vector, vídeo, audio, 3D, diseño y ofimática en una ventana.", "Фото, вектор, видео, звук, 3D, дизайн и офис в одном окне.", "照片、矢量、视频、音频、3D、设计和办公集于一窗。", "写真、ベクター、動画、音声、3D、デザイン、オフィスを一つの画面で。"],
    "Open Studio": ["Studio'yu aç", "Abrir Studio", "Открыть Studio", "打开 Studio", "Studioを開く"],
    "Run a model inside this tab.": ["Bu sekmenin içinde model çalıştır.", "Ejecuta un modelo en esta pestaña.", "Запустите модель в этой вкладке.", "在此标签页中运行模型。", "このタブでモデルを動かす。"],
    "The inference engine is compiled to WebAssembly and uses your GPU through WebGPU where the browser allows it.": ["Çıkarım motoru WebAssembly'ye derlenmiştir; tarayıcı izin verirse WebGPU ile ekran kartını kullanır.", "El motor de inferencia está compilado a WebAssembly y usa tu GPU mediante WebGPU si el navegador lo permite.", "Движок инференса собран в WebAssembly и использует GPU через WebGPU, если браузер это позволяет.", "推理引擎编译为 WebAssembly，在浏览器允许时通过 WebGPU 使用你的显卡。", "推論エンジンはWebAssemblyにコンパイルされ、ブラウザが許可すればWebGPUでGPUを使います。"],
    "Open the chat": ["Sohbeti aç", "Abre el chat", "Откройте чат", "打开对话", "チャットを開く"],
    "Go to the model hub, or press Open GGUF for a file of your own.": ["Model merkezine git ya da kendi dosyan için Open GGUF'a bas.", "Ve al centro de modelos o pulsa Open GGUF para usar tu archivo.", "Зайдите в хаб моделей или нажмите Open GGUF для своего файла.", "进入模型中心，或点击 Open GGUF 使用自己的文件。", "モデルハブへ。手元のファイルは Open GGUF で。"],
    "Pick a small model": ["Küçük bir model seç", "Elige un modelo pequeño", "Выберите небольшую модель", "选择一个小模型", "小さなモデルを選ぶ"],
    "It is downloaded from Hugging Face into your browser's private files.": ["Hugging Face'ten tarayıcının özel dosyalarına indirilir.", "Se descarga de Hugging Face a los archivos privados del navegador.", "Она загружается с Hugging Face в приватные файлы браузера.", "它从 Hugging Face 下载到浏览器的私有存储。", "Hugging Faceからブラウザ専用の保存領域にダウンロードされます。"],
    "Ask": ["Sor", "Pregunta", "Спрашивайте", "提问", "質問する"],
    "Your messages are answered on your own computer.": ["Mesajların kendi bilgisayarında yanıtlanır.", "Tus mensajes se responden en tu propio equipo.", "Ответы формируются на вашем компьютере.", "你的消息在你自己的电脑上得到回答。", "回答はあなたのPC上で生成されます。"],
    "Inference engine": ["Çıkarım motoru", "Motor de inferencia", "Движок инференса", "推理引擎", "推論エンジン"],
    "More than a hundred model architectures from GGUF and Hugging Face files, on CPUs and GPUs.": ["GGUF ve Hugging Face dosyalarından yüzden fazla model mimarisi, CPU ve GPU'da.", "Más de cien arquitecturas desde archivos GGUF y Hugging Face, en CPU y GPU.", "Более ста архитектур из файлов GGUF и Hugging Face, на CPU и GPU.", "支持 GGUF 和 Hugging Face 文件的一百多种模型架构，CPU 和 GPU 均可。", "GGUFとHugging Faceの100以上のモデル構造をCPUとGPUで。"],
    "Containers, codecs, audio DSP and imaging in Rust.": ["Rust ile kapsayıcılar, kodekler, ses işleme ve görüntü.", "Contenedores, códecs, DSP de audio e imagen en Rust.", "Контейнеры, кодеки, обработка звука и изображений на Rust.", "用 Rust 实现的容器、编解码、音频处理和图像。", "Rust製のコンテナ、コーデック、音声DSP、画像処理。"],
    "TLS, HTTP, WebSocket and proxies.": ["TLS, HTTP, WebSocket ve vekil sunucular.", "TLS, HTTP, WebSocket y proxies.", "TLS, HTTP, WebSocket и прокси.", "TLS、HTTP、WebSocket 和代理。", "TLS、HTTP、WebSocket、プロキシ。"],
    "Git in pure Rust, with clone, fetch and push over HTTPS.": ["Saf Rust ile Git; HTTPS üzerinden clone, fetch ve push.", "Git en Rust puro, con clone, fetch y push por HTTPS.", "Git на чистом Rust: clone, fetch и push по HTTPS.", "纯 Rust 实现的 Git，支持通过 HTTPS 的 clone、fetch 和 push。", "純RustのGit。HTTPSでclone、fetch、push。"],
    "Lets a model read past the context it was trained on.": ["Modelin eğitildiği bağlamdan daha uzununu okumasını sağlar.", "Permite a un modelo leer más allá del contexto con que se entrenó.", "Позволяет модели читать дальше контекста обучения.", "让模型读取超出训练时上下文长度的内容。", "学習時のコンテキスト長を超えて読めるようにします。"],
    "Fine-tuning that merges back into the model exactly.": ["Modele birebir geri birleşen ince ayar.", "Ajuste fino que se fusiona de vuelta en el modelo con exactitud.", "Дообучение, которое точно вливается обратно в модель.", "可精确合并回模型的微调。", "モデルに正確に統合できるファインチューニング。"],
    "In the browser": ["Tarayıcıda", "En el navegador", "В браузере", "浏览器中可用", "ブラウザでできること"],
    "Chat with local GGUF models": ["Yerel GGUF modellerle sohbet", "Chat con modelos GGUF locales", "Чат с локальными моделями GGUF", "与本地 GGUF 模型对话", "ローカルGGUFモデルと会話"],
    "Model hub search and downloads": ["Model merkezinde arama ve indirme", "Búsqueda y descargas de modelos", "Поиск и загрузка моделей", "模型搜索与下载", "モデルの検索とダウンロード"],
    "Memory, instructions and chat history": ["Bellek, talimatlar ve sohbet geçmişi", "Memoria, instrucciones e historial", "Память, инструкции и история", "记忆、指令和历史记录", "メモリ、指示、履歴"],
    "Editing files in the IDE, and Studio's browser tools": ["IDE'de dosya düzenleme ve Studio'nun tarayıcı araçları", "Edición en el IDE y herramientas web de Studio", "Редактирование в IDE и веб-инструменты Studio", "在 IDE 中编辑文件，使用 Studio 的网页工具", "IDEでの編集とStudioのブラウザ向けツール"],
    "Everything saved stays in this browser": ["Kaydedilen her şey bu tarayıcıda kalır", "Todo lo guardado se queda en este navegador", "Всё сохранённое остаётся в этом браузере", "保存的内容都留在此浏览器", "保存データはこのブラウザに残ります"],
    "Needs the desktop app": ["Masaüstü uygulaması gerekir", "Requiere la app de escritorio", "Нужно настольное приложение", "需要桌面应用", "デスクトップ版が必要"],
    "Agents that run commands and edit your disk": ["Komut çalıştıran ve diskini düzenleyen ajanlar", "Agentes que ejecutan comandos y editan tu disco", "Агенты, выполняющие команды и меняющие файлы", "执行命令、修改磁盘的智能体", "コマンドを実行しディスクを編集するエージェント"],
    "Terminals, git, builds and debugging": ["Terminal, git, derleme ve hata ayıklama", "Terminales, git, compilación y depuración", "Терминалы, git, сборка и отладка", "终端、git、构建和调试", "ターミナル、git、ビルド、デバッグ"],
    "Training and media generation": ["Eğitim ve medya üretimi", "Entrenamiento y generación multimedia", "Обучение и генерация медиа", "训练和媒体生成", "学習とメディア生成"],
    "Large models beyond what a tab can hold": ["Bir sekmeye sığmayacak büyük modeller", "Modelos grandes que no caben en una pestaña", "Большие модели, не помещающиеся во вкладку", "超出标签页容量的大模型", "タブに収まらない大型モデル"],
    "Open Cascade": ["Cascade'i aç", "Abrir Cascade", "Открыть Cascade", "打开 Cascade", "Cascadeを開く"],
    "Cascade, made by washedbucket. BSD 3-Clause.": ["Cascade, washedbucket yapımı. BSD 3-Clause.", "Cascade, hecho por washedbucket. BSD 3-Clause.", "Cascade, réalisé par washedbucket. BSD 3-Clause.", "Cascade, von washedbucket. BSD 3-Clause."],
    "Fix the failing test in my project": ["Projemdeki başarısız testi düzelt", "Arregla la prueba que falla en mi proyecto", "Исправь упавший тест в моём проекте", "修复我项目中失败的测试", "プロジェクトの失敗しているテストを直して"],
    "Summarize this document": ["Bu belgeyi özetle", "Resume este documento", "Кратко перескажи этот документ", "总结这份文档", "この文書を要約して"],
    "Make a logo sketch": ["Bir logo taslağı çiz", "Haz un boceto de logo", "Нарисуй эскиз логотипа", "画一个徽标草图", "ロゴの下書きを作って"],
    "Found it: the test expects 3 items but the list has 4. I changed the expected value and ran the tests again. All passed.": ["Buldum: test 3 öğe bekliyor ama listede 4 var. Beklenen değeri düzelttim ve testleri yeniden çalıştırdım. Hepsi geçti.", "Lo encontré: la prueba espera 3 elementos pero la lista tiene 4. Cambié el valor esperado y volví a ejecutar las pruebas. Todas pasaron.", "Нашёл: тест ждёт 3 элемента, а в списке 4. Я поправил ожидаемое значение и снова запустил тесты. Все прошли.", "找到了：测试期望 3 项，但列表有 4 项。我修改了期望值并重新运行测试，全部通过。", "原因が分かりました。テストは3件を期待していますが、リストには4件あります。期待値を直してテストを再実行し、すべて通りました。"],
    "Three points: the plan is approved, the budget is unchanged, and the launch moves to May.": ["Üç madde: plan onaylandı, bütçe değişmedi ve lansman Mayıs'a kaydı.", "Tres puntos: el plan está aprobado, el presupuesto no cambia y el lanzamiento pasa a mayo.", "Три пункта: план утверждён, бюджет не изменился, запуск переносится на май.", "三点：计划已批准，预算不变，发布推迟到五月。", "3点です。計画は承認され、予算は変わらず、公開は5月に延期されます。"],
    "Here is a sketch idea: a brush stroke shaped like a C, in white on dark gray. Open Studio to draw it.": ["Taslak fikri: koyu gri üzerine beyaz, C şeklinde bir fırça darbesi. Çizmek için Studio'yu aç.", "Idea de boceto: una pincelada con forma de C, en blanco sobre gris oscuro. Abre Studio para dibujarla.", "Идея эскиза: мазок кисти в форме буквы C, белый на тёмно-сером. Откройте Studio, чтобы нарисовать.", "草图思路：深灰底上的白色 C 形笔触。打开 Studio 来绘制。", "案：濃いグレーの背景に白い筆のC字ストローク。Studioを開いて描けます。"],
    "This is a demo with prepared answers. Open the app to talk to a model on your own computer.": ["Bu, hazır yanıtlı bir demo. Kendi bilgisayarındaki bir modelle konuşmak için uygulamayı aç.", "Esto es una demo con respuestas preparadas. Abre la app para hablar con un modelo en tu equipo.", "Это демо с готовыми ответами. Откройте приложение, чтобы говорить с моделью на своём компьютере.", "这是带预设回答的演示。打开应用，与你自己电脑上的模型对话。", "これは用意した返答のデモです。アプリを開くと、自分のコンピューターのモデルと話せます。"],
    "Sort my downloads folder": ["İndirilenler klasörümü düzenle", "Ordena mi carpeta de descargas", "Разложи мою папку загрузок", "整理我的下载文件夹", "ダウンロードフォルダーを整理して"],
    "Reading 128 files": ["128 dosya okunuyor", "Leyendo 128 archivos", "Чтение 128 файлов", "正在读取 128 个文件", "128 件のファイルを読み込み中"],
    "Grouping them by type": ["Türe göre gruplanıyor", "Agrupando por tipo", "Группировка по типу", "按类型分组", "種類ごとにグループ化"],
    "Moving them into folders": ["Klasörlere taşınıyor", "Moviendo a carpetas", "Перенос в папки", "移动到文件夹", "フォルダーへ移動"],
    "Done: 128 files sorted": ["Bitti: 128 dosya düzenlendi", "Listo: 128 archivos ordenados", "Готово: 128 файлов разложено", "完成：已整理 128 个文件", "完了：128 件を整理しました"],
    "Run again": ["Yeniden çalıştır", "Repetir", "Запустить снова", "重新运行", "もう一度実行"],
    "Use": ["Kullan", "Usar", "Выбрать", "使用", "使う"],
    "Opens in Studio": ["Studio'da açılır", "Se abre en Studio", "Открывается в Studio", "在 Studio 中打开", "Studioで開く"],
    "Search chats": ["Sohbetlerde ara", "Buscar en chats", "Поиск по чатам", "搜索对话", "チャットを検索"],
    "The shared foundation: files, a sealed key store, codecs and parsers.": ["Ortak temel: dosyalar, mühürlü anahtar deposu, kodekler ve ayrıştırıcılar.", "La base compartida: archivos, un almacén de claves sellado, códecs y analizadores.", "Общая основа: файлы, защищённое хранилище ключей, кодеки и парсеры.", "共用基础：文件、加密密钥库、编解码器和解析器。", "共通の基盤：ファイル、封印された鍵ストア、コーデック、パーサー。"],
    "My own rendering library: text, layout and drawing, on every platform and in the browser.": ["Kendi çizim kütüphanemiz: metin, yerleşim ve çizim; her platformda ve tarayıcıda.", "Nuestra propia biblioteca de renderizado: texto, diseño y dibujo, en cada plataforma y en el navegador.", "Наша собственная библиотека отрисовки: текст, раскладка и рисование на любой платформе и в браузере.", "我们自己的渲染库：文字、布局与绘制，支持所有平台和浏览器。", "独自の描画ライブラリ：テキスト、レイアウト、描画を全プラットフォームとブラウザーで。"],
    "The application framework: apps run from a pack, and Tauri and Electron names keep working.": ["Uygulama çatısı: uygulamalar bir paketten çalışır, Tauri ve Electron adları aynen çalışmaya devam eder.", "El framework de aplicaciones: las apps se ejecutan desde un paquete y los nombres de Tauri y Electron siguen funcionando.", "Фреймворк приложений: приложения запускаются из пакета, а имена Tauri и Electron продолжают работать.", "应用框架：应用从一个包运行，Tauri 和 Electron 的接口名称仍然可用。", "アプリケーションフレームワーク：アプリはパックから動き、TauriとElectronの名前もそのまま使えます。"],
    "A reactive UI library that patches exactly what changed, drawn by Nrl.": ["Tam olarak değişeni güncelleyen, Nrl ile çizilen reaktif arayüz kütüphanesi.", "Una biblioteca de UI reactiva que actualiza justo lo que cambió, dibujada por Nrl.", "Реактивная библиотека интерфейса, которая обновляет только изменившееся и рисуется через Nrl.", "响应式界面库，只更新变化的部分，由 Nrl 绘制。", "変更された部分だけを更新するリアクティブUIライブラリ。描画はNrl。"],
  };
  const nodes = [];
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n; (n = walk.nextNode());) if (T[n.data.trim()]) nodes.push([n, n.data]);
  let idx = -1;
  let chosen = false;
  const root = document.getElementById("lang");
  root.innerHTML = '<button type="button" aria-haspopup="listbox" aria-expanded="false"><span></span><svg viewBox="0 0 12 12" aria-hidden="true"><path d="M2 4.5 6 8.5 10 4.5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg></button><ul role="listbox" tabindex="-1" hidden></ul>';
  const btn = root.firstChild, list = root.lastChild, label = btn.firstChild;
  for (const [k, v] of Object.entries(LANGS)) {
    const li = document.createElement("li");
    li.setAttribute("role", "option");
    li.dataset.v = k;
    li.textContent = v;
    list.appendChild(li);
  }
  const items = [...list.children];
  const lit = (i) => items.forEach((li, n) => li.classList.toggle("cur", n === i));
  function menu(open) {
    list.hidden = !open;
    btn.setAttribute("aria-expanded", String(open));
    root.classList.toggle("open", open);
    if (open) lit(items.findIndex((li) => li.getAttribute("aria-selected") === "true"));
  }
  function apply(lang) {
    idx = ORDER.indexOf(lang);
    const cur = idx < 0 ? "en" : lang;
    for (const [n, en] of nodes) n.data = idx < 0 ? en : en.replace(en.trim(), T[en.trim()][idx]);
    document.documentElement.lang = cur;
    label.textContent = LANGS[cur];
    items.forEach((li) => li.setAttribute("aria-selected", String(li.dataset.v === cur)));
    document.dispatchEvent(new Event("langchange"));
  }
  function choose(lang) {
    chosen = true;
    apply(lang);
    menu(false);
    btn.focus();
    try { localStorage.setItem("cascade.site.lang", lang); } catch {}
  }
  btn.onclick = () => menu(list.hidden);
  list.onclick = (e) => { const li = e.target.closest("li"); if (li) choose(li.dataset.v); };
  root.onkeydown = (e) => {
    const at = items.findIndex((li) => li.classList.contains("cur"));
    if (e.key === "Escape") { menu(false); btn.focus(); return; }
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (list.hidden) { menu(true); return; }
      lit((at + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length);
    } else if ((e.key === "Enter" || e.key === " ") && !list.hidden && at >= 0) {
      e.preventDefault();
      choose(items[at].dataset.v);
    }
  };
  document.addEventListener("pointerdown", (e) => { if (!root.contains(e.target)) menu(false); });
  window.cascadeLang = { t: (s) => (idx < 0 || !T[s] ? s : T[s][idx]) };
  let saved = null;
  try { saved = localStorage.getItem("cascade.site.lang"); } catch {}
  apply(saved || (navigator.language || "en").slice(0, 2));
  // Without a choice of its own, the page follows the country the visit comes from (one request for the country code,
  // cached in this browser). A country outside the table, or a failed request, leaves the browser's language.
  const BY_COUNTRY = { TR: "tr", ES: "es", MX: "es", AR: "es", CO: "es", CL: "es", PE: "es", VE: "es", EC: "es", GT: "es", CU: "es", BO: "es", DO: "es", HN: "es", PY: "es", SV: "es", NI: "es", CR: "es", PA: "es", UY: "es", RU: "ru", BY: "ru", CN: "zh", TW: "zh", HK: "zh", MO: "zh", JP: "ja" };
  const follow = (country) => { if (!chosen && BY_COUNTRY[country]) apply(BY_COUNTRY[country]); };
  if (!saved) {
    let country = null;
    try { country = localStorage.getItem("cascade.site.country"); } catch {}
    if (country) follow(country);
    else fetch("https://get.geojs.io/v1/ip/country.json", { signal: AbortSignal.timeout(2500) })
      .then((r) => r.json())
      .then((j) => { try { localStorage.setItem("cascade.site.country", j.country); } catch {} follow(j.country); })
      .catch(() => {});
  }
})();
