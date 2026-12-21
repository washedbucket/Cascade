<p align="center"><img src="brand/cascade-wordmark.png" width="480" alt="Cascade"></p>

<p align="center"><b>A local-first AI workspace that runs on ymy own computer.</b><br>
Chat, agents, coding, a model hub, training, image, video and sound generation, search and a private browser.<br>
Written in Rust, from the network stack up.</p>

<p align="center">
  <a href="LICENSE.md"><img src="https://img.shields.io/badge/license-BSD--3--Clause-blue" alt="License"></a>
  <img src="https://img.shields.io/badge/rust-1.90%2B-orange?logo=rust" alt="Rust 1.90+">
  <img src="https://img.shields.io/badge/platforms-Windows%20%7C%20Linux%20%7C%20macOS-555" alt="Platforms">
</p>

[English](#) · [Türkçe](#türkçe) · [Español](#español) · [Русский](#русский) · [中文](#中文) · [日本語](#日本語)

Models, chats, files and keys stay on your machine unless you choose a provider. This repository holds the app; the
engine, Studio, the IDE and the libraries live in the repositories next to it.

## Products

| Product | Folder | What it is | License |
| --- | --- | --- | --- |
| **Cascade** | `frontend/` + `harness/` | The desktop app and the `cascade` terminal tool: chat with local and provider models, agents and coding agents, a model hub, training, image, video and sound generation, search and a browser | BSD 3-Clause |
| **Cascade Engine** | `../Cascade-Engine/engine/` | Runs more than a hundred model architectures from GGUF and Hugging Face files on CPUs and on NVIDIA, AMD, Intel and Apple GPUs | BSD 3-Clause |
| **Cascade Studio** | `../Studio/` | Photo, vector, video, motion, audio, 3D, design and office apps in one window, with AI or without it, or each app on its own | BSD 3-Clause |
| **Cascade IDE** | `../Ide/` | A fast, local-first code editor with its own language engine, build, debug, terminal, git, HTTP client and database tools; also a plain text editor | BSD 3-Clause |
| **Mediaplumber** | `../Mediaplumber/media-framework/` | Containers, codecs, audio DSP and imaging in pure Rust, with no FFmpeg | BSD 3-Clause |
| **Reach** | `../Cascade-Engine/reach/` | Lets a model read past the context it was trained on, without retraining | BSD 3-Clause |
| **Cascade adapter** | `../Cascade-Engine/train/` | The fine-tuning adapter: a magnitude and a low-rank path that merge into the model exactly | BSD 3-Clause |
| **Netwrd** | `../Netwrd/` | The network stack: Happy Eyeballs, TLS, HTTP/1.1 client and server, WebSocket, SOCKS5 and HTTP proxies | BSD 3-Clause |
| **Git** | `../Git/` | Git in pure Rust: objects, packs, index, refs, diff, merge, clone, fetch and push over HTTPS | BSD 3-Clause |
| **Libs** | `../Libs/` | My own versions of common libraries (TOML, YAML, Unicode, crypto, compression, encodings) plus files and encryption at rest | BSD 3-Clause |

Everything here is BSD 3-Clause; see [LICENSE.md](LICENSE.md). Code taken from other projects keeps its own license.

## Download

Cascade releases are on the [Releases page](../../releases): the desktop app (.exe, .msi, .dmg, .deb, .rpm,
.AppImage), the `cascade` command line tool, `cascade-bridge`, the Android and iOS apps, the editor and browser
extensions, the Docker image and the MCP servers. Builds cover Windows, macOS, Linux, FreeBSD, NetBSD and
OpenBSD. Studio, the IDE, Git, Minis and the other projects release from their own repositories.

## Build from source

You need Rust (stable, 1.90 or newer) and, for the apps, Node.js 20 or newer and the system web view libraries
(WebView2 on Windows, WebKitGTK 4.1 on Linux).

Clone the repositories side by side. The path dependencies expect the folder names to equal the repository names:
`Cascade-Engine`, `Libs`, `Netwrd`, `LwLaF`, `Mediaplumber`, `Git`, `Studio`, `Ide` and `Minis`. Then build inside each one:

```sh
cargo build --release                                    # in Cascade: the cascade tool
cd frontend && npm ci && npx tauri build                 # in Cascade: the desktop app installer
cargo build --release                                    # in Studio or Ide: that product
```

After a change, `cargo build` rebuilds only the crates the change
reaches, so work in one part does not rebuild the others.

GPU backends: `--features gpu` (Vulkan, Metal, DirectX 12) is on by default in the apps; add `--features cuda` for
NVIDIA (CUDA Toolkit on PATH). Each product's README has the details.

## Configuration

Everything works without configuration. The settings that can come from the environment (data folders, engine
threads and GPU limits, git tokens and the browser proxy) are listed with a short note each in
[.env.example](.env.example).

Cascade keeps its data in two places: its own data folder (`CASCADE_HOME`, else the platform's data folder) and the
workspace's `.cascade/` folder. Folders from the app's earlier names are moved to these the first time Cascade starts.

## Documentation

- [docs/README.md](docs/README.md): what the repository does.
- [CONTRIBUTING.md](CONTRIBUTING.md): how to make and check a change.

## Repository layout

```text
.
├── frontend/            Cascade desktop app (Tauri) and the native interface
├── harness/             assistant, tools, connectors, training, cascade (crate cascade-cli)
├── se/                metasearch engine, Dockerfile
├── browser/             browser checks and filtering proxy
├── web/                 the browser version
├── mcps/                MCP servers for the media framework and Cascade Studio
├── docs/                documentation and the logo (brand/)
└── .github/workflows/   CI and release workflows
```

---

## Türkçe

<p align="center"><b>Kendi bilgisayarınızda çalışan, yerel öncelikli bir yapay zekâ çalışma alanı.</b><br>
Sohbet, ajanlar, kodlama, bir model merkezi, eğitim, görüntü, video ve ses üretimi, arama ve özel bir tarayıcı.<br>
Ağ yığınından başlayarak Rust ile yazılmıştır.</p>

Modeller, sohbetler, dosyalar ve anahtarlar, bir sağlayıcı seçmediğiniz sürece makinenizde kalır. Bu depo uygulamayı içerir; motor, Studio, IDE ve kütüphaneler ise yanındaki depolarda bulunur.

### Ürünler

| Ürün | Klasör | Açıklama | Lisans |
| --- | --- | --- | --- |
| **Cascade** | `frontend/` + `harness/` | Masaüstü uygulaması ve `cascade` terminal aracı: yerel ve sağlayıcı modelleriyle sohbet, ajanlar ve kodlama ajanları, bir model merkezi, eğitim, görüntü, video ve ses üretimi, arama ve bir tarayıcı | BSD 3-Clause |
| **Cascade Engine** | `../Cascade-Engine/engine/` | GGUF ve Hugging Face dosyalarından, CPU'larda ve NVIDIA, AMD, Intel ve Apple GPU'larında yüzden fazla model mimarisini çalıştırır | BSD 3-Clause |
| **Cascade Studio** | `../Studio/` | Tek pencerede fotoğraf, vektör, video, hareket, ses, 3B, tasarım ve ofis uygulamaları; yapay zekâ ile veya yapay zekâsız, ya da her uygulama ayrı olarak | BSD 3-Clause |
| **Cascade IDE** | `../Ide/` | Kendi dil motoru, derleme, hata ayıklama, terminal, git, HTTP istemcisi ve veritabanı araçlarıyla hızlı, yerel öncelikli bir kod editörü; ayrıca düz bir metin editörü | BSD 3-Clause |
| **Mediaplumber** | `../Mediaplumber/media-framework/` | Konteynerler, kodekler, ses DSP ve görüntü işleme; saf Rust ile, FFmpeg olmadan | BSD 3-Clause |
| **Reach** | `../Cascade-Engine/reach/` | Bir modelin, eğitildiği bağlamın ötesini yeniden eğitmeden okumasını sağlar | BSD 3-Clause |
| **Cascade adapter** | `../Cascade-Engine/train/` | Ince ayar adaptörü: modele tam olarak birleşen bir büyüklük yolu ve düşük dereceli bir yol | BSD 3-Clause |
| **Netwrd** | `../Netwrd/` | Ağ yığını: Happy Eyeballs, TLS, HTTP/1.1 istemci ve sunucu, WebSocket, SOCKS5 ve HTTP proxy'leri | BSD 3-Clause |
| **Git** | `../Git/` | Saf Rust ile Git: nesneler, paketler, indeks, referanslar, diff, birleştirme, HTTPS üzerinden clone, fetch ve push | BSD 3-Clause |
| **Libs** | `../Libs/` | Yaygın kütüphanelerin (TOML, YAML, Unicode, kriptografi, sıkıştırma, kodlamalar) bizim sürümlerimiz; ayrıca dosyalar ve durağan veriler için şifreleme | BSD 3-Clause |

Buradaki her şey BSD 3-Clause lisanslıdır; bkz. [LICENSE.md](LICENSE.md). Diğer projelerden alınan kod kendi lisansını korur.

### İndirme

Cascade sürümleri [Sürümler sayfasında](../../releases) yer alır: masaüstü uygulaması (.exe, .msi, .dmg, .deb, .rpm, .AppImage), `cascade` komut satırı aracı, `cascade-bridge`, Android ve iOS uygulamaları, editör ve tarayıcı eklentileri, Docker imajı ve MCP sunucuları. Derlemeler Windows, macOS, Linux, FreeBSD, NetBSD ve OpenBSD için hazırlanır. Studio, IDE, Git, Minis ve diğer projeler kendi depolarından sürümlenir.

### Kaynaktan derleme

Rust (kararlı, 1.90 veya üstü) ve uygulamalar için Node.js 20 veya üstü ile sistemin web görünümü kütüphaneleri gerekir (Windows'ta WebView2, Linux'ta WebKitGTK 4.1).

Depoları yan yana klonlayın. Yol bağımlılıkları klasör adlarının depo adlarıyla aynı olmasını bekler: `Cascade-Engine`, `Libs`, `Netwrd`, `LwLaF`, `Mediaplumber`, `Git`, `Studio`, `Ide` ve `Minis`. Ardından her birinin içinde derleyin:

```sh
cargo build --release                                    # in Cascade: the cascade tool
cd frontend && npm ci && npx tauri build                 # in Cascade: the desktop app installer
cargo build --release                                    # in Studio or Ide: that product
```

Bir değişiklikten sonra `cargo build` yalnızca değişikliğin etkilediği crate'leri yeniden derler; dolayısıyla bir bölümdeki iş diğerlerini yeniden derlemez.

GPU arka uçları: `--features gpu` (Vulkan, Metal, DirectX 12) uygulamalarda varsayılan olarak açıktır; NVIDIA için `--features cuda` ekleyin (CUDA Toolkit PATH üzerinde olmalıdır). Ayrıntılar her ürünün README dosyasındadır.

### Yapılandırma

Her şey yapılandırma olmadan çalışır. Ortamdan alınabilen ayarlar (veri klasörleri, motor iş parçacıkları ve GPU sınırları, git belirteçleri ve tarayıcı proxy'si), her biri kısa bir notla [.env.example](.env.example) dosyasında listelenmiştir.

Cascade verilerini iki yerde tutar: kendi veri klasöründe (`CASCADE_HOME`, yoksa platformun veri klasörü) ve çalışma alanının `.cascade/` klasöründe. Uygulamanın önceki adlarından kalan klasörler, Cascade ilk kez başlatıldığında bu konumlara taşınır.

### Belgeler

- [docs/README.md](docs/README.md): deponun ne yaptığı.
- [CONTRIBUTING.md](CONTRIBUTING.md): bir değişikliğin nasıl yapılıp kontrol edileceği.

### Depo yapısı

```text
.
├── frontend/            Cascade desktop app (Tauri) and the native interface
├── harness/             assistant, tools, connectors, training, cascade (crate cascade-cli)
├── se/                metasearch engine, Dockerfile
├── browser/             browser checks and filtering proxy
├── web/                 the browser version
├── mcps/                MCP servers for the media framework and Cascade Studio
├── docs/                documentation and the logo (brand/)
└── .github/workflows/   CI and release workflows
```

---

## Español

<p align="center"><b>Un espacio de trabajo de IA local que se ejecuta en tu propio ordenador.</b><br>
Chat, agentes, programación, un centro de modelos, entrenamiento, generación de imágenes, vídeo y sonido, búsqueda y un navegador privado.<br>
Escrito en Rust, desde la pila de red hacia arriba.</p>

Los modelos, los chats, los archivos y las claves se quedan en tu equipo, salvo que elijas un proveedor. Este repositorio contiene la aplicación; el motor, Studio, el IDE y las bibliotecas viven en los repositorios que están junto a él.

### Productos

| Producto | Carpeta | Qué es | Licencia |
| --- | --- | --- | --- |
| **Cascade** | `frontend/` + `harness/` | La aplicación de escritorio y la herramienta de terminal `cascade`: chat con modelos locales y de proveedores, agentes y agentes de programación, un centro de modelos, entrenamiento, generación de imágenes, vídeo y sonido, búsqueda y un navegador | BSD 3-Clause |
| **Cascade Engine** | `../Cascade-Engine/engine/` | Ejecuta más de cien arquitecturas de modelos a partir de archivos GGUF y de Hugging Face, en CPU y en GPU de NVIDIA, AMD, Intel y Apple | BSD 3-Clause |
| **Cascade Studio** | `../Studio/` | Aplicaciones de foto, vector, vídeo, animación, audio, 3D, diseño y ofimática en una sola ventana, con IA o sin ella, o cada aplicación por separado | BSD 3-Clause |
| **Cascade IDE** | `../Ide/` | Un editor de código rápido y local, con su propio motor de lenguaje, herramientas de compilación, depuración, terminal, git, cliente HTTP y bases de datos; también es un editor de texto simple | BSD 3-Clause |
| **Mediaplumber** | `../Mediaplumber/media-framework/` | Contenedores, códecs, DSP de audio y tratamiento de imagen en Rust puro, sin FFmpeg | BSD 3-Clause |
| **Reach** | `../Cascade-Engine/reach/` | Permite que un modelo lea más allá del contexto con el que fue entrenado, sin reentrenarlo | BSD 3-Clause |
| **Cascade adapter** | `../Cascade-Engine/train/` | El adaptador de ajuste fino: una vía de magnitud y otra de bajo rango que se fusionan con el modelo de forma exacta | BSD 3-Clause |
| **Netwrd** | `../Netwrd/` | La pila de red: Happy Eyeballs, TLS, cliente y servidor HTTP/1.1, WebSocket, proxies SOCKS5 y HTTP | BSD 3-Clause |
| **Git** | `../Git/` | Git en Rust puro: objetos, paquetes, índice, referencias, diff, fusión, clonado, fetch y push por HTTPS | BSD 3-Clause |
| **Libs** | `../Libs/` | Nuestras propias versiones de bibliotecas comunes (TOML, YAML, Unicode, criptografía, compresión, codificaciones) y cifrado de archivos en reposo | BSD 3-Clause |

Todo aquí es BSD 3-Clause; véase [LICENSE.md](LICENSE.md). El código tomado de otros proyectos conserva su propia licencia.

### Descarga

Las versiones de Cascade están en la [página de versiones](../../releases): la aplicación de escritorio (.exe, .msi, .dmg, .deb, .rpm, .AppImage), la herramienta de línea de comandos `cascade`, `cascade-bridge`, las aplicaciones para Android e iOS, las extensiones del editor y del navegador, la imagen de Docker y los servidores MCP. Las compilaciones cubren Windows, macOS, Linux, FreeBSD, NetBSD y OpenBSD. Studio, el IDE, Git, Minis y los demás proyectos publican sus versiones desde sus propios repositorios.

### Compilar desde el código fuente

Necesitas Rust (estable, 1.90 o posterior) y, para las aplicaciones, Node.js 20 o posterior y las bibliotecas de vista web del sistema (WebView2 en Windows, WebKitGTK 4.1 en Linux).

Clona los repositorios uno junto a otro. Las dependencias por ruta esperan que los nombres de carpeta sean iguales a los de los repositorios: `Cascade-Engine`, `Libs`, `Netwrd`, `LwLaF`, `Mediaplumber`, `Git`, `Studio`, `Ide` y `Minis`. Después compila dentro de cada uno:

```sh
cargo build --release                                    # in Cascade: the cascade tool
cd frontend && npm ci && npx tauri build                 # in Cascade: the desktop app installer
cargo build --release                                    # in Studio or Ide: that product
```

Tras un cambio, `cargo build` solo recompila los crates que el cambio afecta, de modo que el trabajo en una parte no recompila las demás.

Backends de GPU: `--features gpu` (Vulkan, Metal, DirectX 12) está activado por defecto en las aplicaciones; añade `--features cuda` para NVIDIA (con el CUDA Toolkit en el PATH). El README de cada producto tiene los detalles.

### Configuración

Todo funciona sin configuración. Los ajustes que pueden venir del entorno (carpetas de datos, hilos del motor y límites de GPU, tokens de git y el proxy del navegador) aparecen en [.env.example](.env.example) con una breve nota cada uno.

Cascade guarda sus datos en dos sitios: su propia carpeta de datos (`CASCADE_HOME`, o si no, la carpeta de datos de la plataforma) y la carpeta `.cascade/` del espacio de trabajo. Las carpetas de los nombres anteriores de la aplicación se mueven a estas la primera vez que se inicia Cascade.

### Documentación

- [docs/README.md](docs/README.md): qué hace el repositorio.
- [CONTRIBUTING.md](CONTRIBUTING.md): cómo hacer y comprobar un cambio.

### Estructura del repositorio

```text
.
├── frontend/            Cascade desktop app (Tauri) and the native interface
├── harness/             assistant, tools, connectors, training, cascade (crate cascade-cli)
├── se/                metasearch engine, Dockerfile
├── browser/             browser checks and filtering proxy
├── web/                 the browser version
├── mcps/                MCP servers for the media framework and Cascade Studio
├── docs/                documentation and the logo (brand/)
└── .github/workflows/   CI and release workflows
```

---

## Русский

<p align="center"><b>Локальное рабочее пространство для ИИ, которое работает на вашем компьютере.</b><br>
Чат, агенты, программирование, центр моделей, обучение, генерация изображений, видео и звука, поиск и приватный браузер.<br>
Написано на Rust, от сетевого стека и выше.</p>

Модели, чаты, файлы и ключи остаются на вашем компьютере, если вы не выбираете провайдера. Этот репозиторий содержит приложение; движок, Studio, IDE и библиотеки находятся в соседних репозиториях.

### Продукты

| Продукт | Папка | Что это | Лицензия |
| --- | --- | --- | --- |
| **Cascade** | `frontend/` + `harness/` | Настольное приложение и терминальный инструмент `cascade`: чат с локальными моделями и моделями провайдеров, агенты и агенты для программирования, центр моделей, обучение, генерация изображений, видео и звука, поиск и браузер | BSD 3-Clause |
| **Cascade Engine** | `../Cascade-Engine/engine/` | Запускает более сотни архитектур моделей из файлов GGUF и Hugging Face на процессорах и на GPU NVIDIA, AMD, Intel и Apple | BSD 3-Clause |
| **Cascade Studio** | `../Studio/` | Приложения для фото, векторной графики, видео, анимации, звука, 3D, дизайна и офисной работы в одном окне, с ИИ или без него, либо каждое приложение отдельно | BSD 3-Clause |
| **Cascade IDE** | `../Ide/` | Быстрый локальный редактор кода со своим языковым движком, сборкой, отладкой, терминалом, git, HTTP-клиентом и инструментами для баз данных; также простой текстовый редактор | BSD 3-Clause |
| **Mediaplumber** | `../Mediaplumber/media-framework/` | Контейнеры, кодеки, аудио DSP и обработка изображений на чистом Rust, без FFmpeg | BSD 3-Clause |
| **Reach** | `../Cascade-Engine/reach/` | Позволяет модели читать текст длиннее контекста, на котором её обучали, без переобучения | BSD 3-Clause |
| **Cascade adapter** | `../Cascade-Engine/train/` | Адаптер тонкой настройки: путь по величине и путь низкого ранга, которые точно вливаются в модель | BSD 3-Clause |
| **Netwrd** | `../Netwrd/` | Сетевой стек: Happy Eyeballs, TLS, клиент и сервер HTTP/1.1, WebSocket, прокси SOCKS5 и HTTP | BSD 3-Clause |
| **Git** | `../Git/` | Git на чистом Rust: объекты, паки, индекс, ссылки, diff, слияние, clone, fetch и push по HTTPS | BSD 3-Clause |
| **Libs** | `../Libs/` | Наши версии распространённых библиотек (TOML, YAML, Unicode, криптография, сжатие, кодировки), а также файлы и шифрование данных в покое | BSD 3-Clause |

Всё здесь распространяется под BSD 3-Clause; см. [LICENSE.md](LICENSE.md). Код, взятый из других проектов, сохраняет их лицензию.

### Загрузка

Релизы Cascade находятся на [странице релизов](../../releases): настольное приложение (.exe, .msi, .dmg, .deb, .rpm, .AppImage), инструмент командной строки `cascade`, `cascade-bridge`, приложения для Android и iOS, расширения для редактора и браузера, образ Docker и MCP-серверы. Сборки есть для Windows, macOS, Linux, FreeBSD, NetBSD и OpenBSD. Studio, IDE, Git, Minis и остальные проекты выпускаются из своих репозиториев.

### Сборка из исходного кода

Нужны Rust (stable, 1.90 или новее) и для приложений — Node.js 20 или новее, а также системные библиотеки веб-представления (WebView2 в Windows, WebKitGTK 4.1 в Linux).

Клонируйте репозитории рядом друг с другом. Зависимости по путям ожидают, что имена папок совпадают с именами репозиториев: `Cascade-Engine`, `Libs`, `Netwrd`, `LwLaF`, `Mediaplumber`, `Git`, `Studio`, `Ide` и `Minis`. Затем соберите каждый из них внутри его папки:

```sh
cargo build --release                                    # in Cascade: the cascade tool
cd frontend && npm ci && npx tauri build                 # in Cascade: the desktop app installer
cargo build --release                                    # in Studio or Ide: that product
```

После изменения `cargo build` пересобирает только те крейты, которых коснулось изменение, поэтому работа в одной части не пересобирает остальные.

Бэкенды GPU: `--features gpu` (Vulkan, Metal, DirectX 12) включён по умолчанию в приложениях; для NVIDIA добавьте `--features cuda` (CUDA Toolkit должен быть в PATH). Подробности есть в README каждого продукта.

### Конфигурация

Всё работает без конфигурации. Настройки, которые могут приходить из окружения (папки данных, потоки движка и ограничения GPU, токены git и прокси браузера), перечислены в [.env.example](.env.example) с короткой пометкой для каждой.

Cascade хранит данные в двух местах: в собственной папке данных (`CASCADE_HOME`, а если её нет — в папке данных платформы) и в папке `.cascade/` рабочего пространства. Папки, созданные под прежними названиями приложения, переносятся сюда при первом запуске Cascade.

### Документация

- [docs/README.md](docs/README.md): что делает репозиторий.
- [CONTRIBUTING.md](CONTRIBUTING.md): как внести и проверить изменение.

### Структура репозитория

```text
.
├── frontend/            Cascade desktop app (Tauri) and the native interface
├── harness/             assistant, tools, connectors, training, cascade (crate cascade-cli)
├── se/                metasearch engine, Dockerfile
├── browser/             browser checks and filtering proxy
├── web/                 the browser version
├── mcps/                MCP servers for the media framework and Cascade Studio
├── docs/                documentation and the logo (brand/)
└── .github/workflows/   CI and release workflows
```

---

## 中文

<p align="center"><b>一个在你自己电脑上运行的本地优先 AI 工作区。</b><br>
聊天、智能体、编程、模型中心、训练、图像、视频和声音生成、搜索以及私密浏览器。<br>
使用 Rust 编写，从网络协议栈开始构建。</p>

除非你选择某个服务提供商，否则模型、聊天记录、文件和密钥都保存在你的机器上。本仓库包含应用本身；引擎、Studio、IDE 和各个库位于相邻的仓库中。

### 产品

| 产品 | 文件夹 | 说明 | 许可证 |
| --- | --- | --- | --- |
| **Cascade** | `frontend/` + `harness/` | 桌面应用和 `cascade` 终端工具：与本地及服务商模型聊天，智能体与编程智能体，模型中心，训练，图像、视频和声音生成，搜索和浏览器 | BSD 3-Clause |
| **Cascade Engine** | `../Cascade-Engine/engine/` | 从 GGUF 和 Hugging Face 文件运行一百多种模型架构，支持 CPU 以及 NVIDIA、AMD、Intel 和 Apple GPU | BSD 3-Clause |
| **Cascade Studio** | `../Studio/` | 在一个窗口中提供图片、矢量、视频、动态、音频、3D、设计和办公应用，可以使用 AI，也可以不用，还可以单独打开每个应用 | BSD 3-Clause |
| **Cascade IDE** | `../Ide/` | 快速、本地优先的代码编辑器，拥有自己的语言引擎，并提供构建、调试、终端、git、HTTP 客户端和数据库工具；同时也是普通文本编辑器 | BSD 3-Clause |
| **Mediaplumber** | `../Mediaplumber/media-framework/` | 容器、编解码器、音频 DSP 和图像处理，纯 Rust 实现，不依赖 FFmpeg | BSD 3-Clause |
| **Reach** | `../Cascade-Engine/reach/` | 让模型在不重新训练的情况下读取超出训练时上下文的内容 | BSD 3-Clause |
| **Cascade adapter** | `../Cascade-Engine/train/` | 微调适配器：包含幅度路径和低秩路径，可以精确地合并回模型 | BSD 3-Clause |
| **Netwrd** | `../Netwrd/` | 网络协议栈：Happy Eyeballs、TLS、HTTP/1.1 客户端和服务器、WebSocket、SOCKS5 和 HTTP 代理 | BSD 3-Clause |
| **Git** | `../Git/` | 纯 Rust 实现的 Git：对象、包文件、索引、引用、diff、合并、通过 HTTPS 的 clone、fetch 和 push | BSD 3-Clause |
| **Libs** | `../Libs/` | 我们自行实现的常用库（TOML、YAML、Unicode、加密、压缩、编码），以及文件和静态数据加密 | BSD 3-Clause |

这里的所有内容均采用 BSD 3-Clause 许可证；详见 [LICENSE.md](LICENSE.md)。来自其他项目的代码保留其原有许可证。

### 下载

Cascade 的发布版本位于[发布页面](../../releases)：桌面应用（.exe、.msi、.dmg、.deb、.rpm、.AppImage）、`cascade` 命令行工具、`cascade-bridge`、Android 和 iOS 应用、编辑器和浏览器扩展、Docker 镜像以及 MCP 服务器。构建版本覆盖 Windows、macOS、Linux、FreeBSD、NetBSD 和 OpenBSD。Studio、IDE、Git、Minis 以及其他项目从各自的仓库发布。

### 从源码构建

需要 Rust（稳定版，1.90 或更高），如果要构建应用，还需要 Node.js 20 或更高版本，以及系统的 Web 视图库（Windows 上为 WebView2，Linux 上为 WebKitGTK 4.1）。

将各仓库并排克隆。路径依赖要求文件夹名称与仓库名称一致：`Cascade-Engine`、`Libs`、`Netwrd`、`LwLaF`、`Mediaplumber`、`Git`、`Studio`、`Ide` 和 `Minis`。然后在每个仓库中分别构建：

```sh
cargo build --release                                    # in Cascade: the cascade tool
cd frontend && npm ci && npx tauri build                 # in Cascade: the desktop app installer
cargo build --release                                    # in Studio or Ide: that product
```

修改之后，`cargo build` 只会重新构建受影响的 crate，因此一个部分的工作不会重新构建其他部分。

GPU 后端：`--features gpu`（Vulkan、Metal、DirectX 12）在应用中默认开启；若使用 NVIDIA，请添加 `--features cuda`（需要 CUDA Toolkit 在 PATH 中）。每个产品的 README 都有详细说明。

### 配置

无需任何配置即可使用。可以通过环境变量设置的选项（数据文件夹、引擎线程和 GPU 限制、git 令牌以及浏览器代理）都列在 [.env.example](.env.example) 中，并附有简短说明。

Cascade 将数据保存在两个位置：自己的数据文件夹（`CASCADE_HOME`，未设置时使用平台的数据文件夹）以及工作区中的 `.cascade/` 文件夹。应用早期名称对应的文件夹会在 Cascade 首次启动时迁移到这些位置。

### 文档

- [docs/README.md](docs/README.md)：仓库的功能说明。
- [CONTRIBUTING.md](CONTRIBUTING.md)：如何进行并检查修改。

### 仓库结构

```text
.
├── frontend/            Cascade desktop app (Tauri) and the native interface
├── harness/             assistant, tools, connectors, training, cascade (crate cascade-cli)
├── se/                metasearch engine, Dockerfile
├── browser/             browser checks and filtering proxy
├── web/                 the browser version
├── mcps/                MCP servers for the media framework and Cascade Studio
├── docs/                documentation and the logo (brand/)
└── .github/workflows/   CI and release workflows
```

---

## 日本語

<p align="center"><b>お使いのコンピューターで動く、ローカルファーストの AI ワークスペース。</b><br>
チャット、エージェント、コーディング、モデルハブ、学習、画像・動画・音声の生成、検索、プライベートブラウザ。<br>
ネットワークスタックから Rust で書かれています。</p>

モデル、チャット、ファイル、キーは、プロバイダーを選ばない限りお使いのマシンに残ります。このリポジトリにはアプリ本体が含まれています。エンジン、Studio、IDE、ライブラリは隣接するリポジトリにあります。

### 製品

| 製品 | フォルダー | 概要 | ライセンス |
| --- | --- | --- | --- |
| **Cascade** | `frontend/` + `harness/` | デスクトップアプリと `cascade` ターミナルツール。ローカルモデルとプロバイダーのモデルとのチャット、エージェントとコーディングエージェント、モデルハブ、学習、画像・動画・音声の生成、検索、ブラウザー | BSD 3-Clause |
| **Cascade Engine** | `../Cascade-Engine/engine/` | GGUF と Hugging Face のファイルから、100 を超えるモデルアーキテクチャを CPU および NVIDIA、AMD、Intel、Apple の GPU で実行 | BSD 3-Clause |
| **Cascade Studio** | `../Studio/` | 写真、ベクター、動画、モーション、音声、3D、デザイン、オフィスのアプリを 1 つのウィンドウにまとめたもの。AI の有無を選べ、各アプリを単独で開くこともできます | BSD 3-Clause |
| **Cascade IDE** | `../Ide/` | 独自の言語エンジンを備えた、高速でローカルファーストなコードエディター。ビルド、デバッグ、ターミナル、git、HTTP クライアント、データベースツールを含みます。プレーンテキストエディターとしても使えます | BSD 3-Clause |
| **Mediaplumber** | `../Mediaplumber/media-framework/` | コンテナー、コーデック、音声 DSP、画像処理を純粋な Rust で実装。FFmpeg は使いません | BSD 3-Clause |
| **Reach** | `../Cascade-Engine/reach/` | 再学習せずに、モデルが学習時の文脈長を超えて読めるようにします | BSD 3-Clause |
| **Cascade adapter** | `../Cascade-Engine/train/` | ファインチューニング用アダプター。モデルに正確にマージされる、大きさの経路と低ランクの経路を持ちます | BSD 3-Clause |
| **Netwrd** | `../Netwrd/` | ネットワークスタック：Happy Eyeballs、TLS、HTTP/1.1 のクライアントとサーバー、WebSocket、SOCKS5 と HTTP のプロキシー | BSD 3-Clause |
| **Git** | `../Git/` | 純粋な Rust による Git：オブジェクト、パック、インデックス、参照、diff、マージ、HTTPS 経由の clone、fetch、push | BSD 3-Clause |
| **Libs** | `../Libs/` | よく使われるライブラリ（TOML、YAML、Unicode、暗号、圧縮、エンコーディング）の独自版と、ファイルおよび保存時の暗号化 | BSD 3-Clause |

ここにあるものはすべて BSD 3-Clause です。詳細は [LICENSE.md](LICENSE.md) を参照してください。他のプロジェクトから取り込んだコードは、それぞれのライセンスに従います。

### ダウンロード

Cascade のリリースは [Releases ページ](../../releases) にあります。デスクトップアプリ（.exe、.msi、.dmg、.deb、.rpm、.AppImage）、`cascade` コマンドラインツール、`cascade-bridge`、Android と iOS のアプリ、エディターとブラウザーの拡張機能、Docker イメージ、MCP サーバーが含まれます。ビルドは Windows、macOS、Linux、FreeBSD、NetBSD、OpenBSD に対応しています。Studio、IDE、Git、Minis などの他のプロジェクトは、それぞれのリポジトリからリリースされます。

### ソースからのビルド

Rust（stable、1.90 以降）が必要です。アプリには Node.js 20 以降と、システムの Web ビューライブラリ（Windows では WebView2、Linux では WebKitGTK 4.1）も必要です。

リポジトリを並べて clone してください。パス依存関係は、フォルダー名がリポジトリ名と同じであることを前提にしています：`Cascade-Engine`、`Libs`、`Netwrd`、`LwLaF`、`Mediaplumber`、`Git`、`Studio`、`Ide`、`Minis`。その後、それぞれのフォルダー内でビルドします：

```sh
cargo build --release                                    # in Cascade: the cascade tool
cd frontend && npm ci && npx tauri build                 # in Cascade: the desktop app installer
cargo build --release                                    # in Studio or Ide: that product
```

変更後の `cargo build` は、その変更の影響を受けるクレートだけを再ビルドするため、ある部分での作業が他の部分を再ビルドすることはありません。

GPU バックエンド：`--features gpu`（Vulkan、Metal、DirectX 12）はアプリでデフォルトで有効です。NVIDIA を使う場合は `--features cuda` を追加してください（CUDA Toolkit が PATH にある必要があります）。詳細は各製品の README にあります。

### 設定

設定がなくても、すべて動作します。環境変数で指定できる設定（データフォルダー、エンジンのスレッド数と GPU の上限、git トークン、ブラウザーのプロキシー）は、それぞれに短い説明を付けて [.env.example](.env.example) に一覧されています。

Cascade はデータを 2 か所に保存します。ひとつは専用のデータフォルダー（`CASCADE_HOME`、未設定の場合はプラットフォームのデータフォルダー）、もうひとつはワークスペースの `.cascade/` フォルダーです。アプリの以前の名前で作られたフォルダーは、Cascade が初めて起動したときにこれらの場所へ移動されます。

### ドキュメント

- [docs/README.md](docs/README.md)：このリポジトリの内容。
- [CONTRIBUTING.md](CONTRIBUTING.md)：変更の加え方と確認の仕方。

### リポジトリの構成

```text
.
├── frontend/            Cascade desktop app (Tauri) and the native interface
├── harness/             assistant, tools, connectors, training, cascade (crate cascade-cli)
├── se/                metasearch engine, Dockerfile
├── browser/             browser checks and filtering proxy
├── web/                 the browser version
├── mcps/                MCP servers for the media framework and Cascade Studio
├── docs/                documentation and the logo (brand/)
└── .github/workflows/   CI and release workflows
```
