<div align="center">

<img src="crates/opticore-app/res/icon.png" width="96" alt="">

# PwR OptiCore

**Windows 10 ve 11 için ölçülebilir, tamamen geri alınabilir sistem optimizasyonu.**
**Measurable, fully reversible system optimisation for Windows 10 and 11.**

[![CI](https://github.com/BagwelPower/PwR-OptiCore/actions/workflows/ci.yml/badge.svg)](https://github.com/BagwelPower/PwR-OptiCore/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/BagwelPower/PwR-OptiCore?include_prereleases&label=s%C3%BCr%C3%BCm%20%2F%20release)](https://github.com/BagwelPower/PwR-OptiCore/releases)
![Windows 10 1607+ | 11](https://img.shields.io/badge/Windows-10%201607%2B%20%7C%2011-0078D4)
[![License: MIT](https://img.shields.io/badge/lisans%20%2F%20license-MIT-green)](LICENSE)

[**⬇ İndir / Download**](https://github.com/BagwelPower/PwR-OptiCore/releases/latest) ·
[🎬 Tanıtım videosu](docs/media/tanitim.mp4) ·
[Türkçe](#türkçe) · [English](#english)

<img src="docs/media/onizleme.gif" width="880" alt="PwR OptiCore">

</div>

---

## Türkçe

### Neden PwR OptiCore?

Çoğu "PC hızlandırıcı" ekranda büyük rakamlar gösterir ama gerçekte ya hiçbir
şey yapmaz ya da bilgisayara zarar verir. PwR OptiCore dört kurala göre yapıldı:

| | |
|---|---|
| 📏 **Ölç, sonra uygula** | Açılış süresi, bellek, başlangıç öğesi ve servis sayısı değişiklikten önce ve yeniden başlattıktan sonra ölçülür; farkı kendiniz görürsünüz. |
| ↩️ **Her şey geri alınabilir** | Hiçbir ayar, eski değeri diske kaydedilmeden değiştirilmez. Tek tek veya tek tıkla hepsini geri alabilirsiniz; yarıda kalan işlemler bir sonraki açılışta kendiliğinden geri alınır. |
| 🔍 **Şeffaflık** | Her ayar ne yaptığını, risk seviyesini ve neyi bozabileceğini açıkça yazar. "Ayrıntılar" altında kayıt defteri yolu gibi teknik bilgiler vardır; tamamı kaynaklarıyla [docs/TWEAKS.md](docs/TWEAKS.md) dosyasında. |
| 🚫 **Plasebo yok** | Etkisi kanıtlanmamış "optimizasyonlar" uygulamada yoktur (aşağıya bakın). |

Uygulamanın kendisi de hafif tutuldu: yalnızca siz açtığınızda çalışır, arka planda
sürekli çalışan bir hizmet kurmaz, telemetri göndermez.

### Özellikler

#### Genel Bakış ve sağlık kontrolü
Donanımınız, Windows sürümünüz ve edisyonunuz, şu anki kullanım, Windows Olay
Günlüğü'nden son açılış süreleri ve size uygun **profil önerisi** (neden önerildiğiyle).
**Sağlık kontrolü** Windows'un bildirdiği disk sağlığını, boş alanı, HDD kullanımını,
yavaş açılışı, çok sayıda başlangıç programını, uzun süredir yeniden başlatılmamayı ve
Windows 10'un destek sonunu denetler; her bulgunun yanında ilgili sayfaya giden bir düğme vardır.

<img src="docs/screenshots/tr/overview.png" width="49%" alt=""> <img src="docs/screenshots/tr/overview-health.png" width="49%" alt="">

#### Bellek: kim ne kadar kullanıyor?
En çok bellek kullanan programlar, hangilerinin Windows ile başladığı ve **somut öneriler**:
"Windows ile başlayan programlar şu anda 364 MB kullanıyor: Spotify, OneDrive" gibi.
"RAM temizleyici" yoktur; neden olmadığı [SSS](#sık-sorulan-sorular)'da.

#### Başlangıç yöneticisi
- Run anahtarları ve Başlangıç klasörleri; yayıncı, dosya yolu ve Windows'un ölçtüğü gecikme.
- Kapatma, **Görev Yöneticisi'nin kullandığı yöntemle** yapılır: hiçbir şey silinmez,
  Görev Yöneticisi aynı durumu gösterir.
- **Görev Yöneticisi'nin göstermediği** arka plan görevleri ve servisleri de listelenir
  (güncelleyiciler, yardımcı programlar). Görevler kapatılır, servisler "El ile"
  başlayacak şekilde ayarlanır (asla "Devre dışı" yapılmaz).
- Windows Güvenliği, antivirüs yazılımları ve tarayıcı güncelleyicileri **korunur**:
  gösterilir ama değiştirilemez.

<img src="docs/screenshots/tr/startup.png" width="49%" alt=""> <img src="docs/screenshots/tr/startup-background.png" width="49%" alt="">

#### Performans
Yüksek / Nihai Performans güç planı (dizüstünde pil uyarısıyla), Oyun Modu, oyun kaydı
(Game DVR), arka plan Store uygulamaları, görsel efektler (anında uygulanır), iki servis
için "gerektiğinde başlat". **Arka plan programları:** Edge'in oturum açılışında önceden
yüklenmesi ve kapatıldıktan sonra açık kalması, Pencere öğeleri / Haberler ve ilgi alanları.

<img src="docs/screenshots/tr/performance.png" width="49%" alt=""> <img src="docs/screenshots/tr/performance-background.png" width="49%" alt="">

#### Temizlik
Geçici dosyalar, küçük resim önbelleği, hata raporları, **tarayıcı önbellekleri**
(Chrome, Edge, Brave, Firefox: çerezlere, oturumlara, geçmişe ve parolalara dokunulmaz;
açık tarayıcı atlanır), **grafik gölgelendirici önbellekleri** ve Geri Dönüşüm Kutusu.
Silmeden önce toplam boyut gösterilir ve onay istenir; kullanımdaki dosyalar atlanıp sayılır.
Haftalık **otomatik temizlik** görevi isteğe bağlıdır. Önceden yüklü Store uygulamaları
incelenmiş bir listeden kaldırılabilir (Store'dan yeniden yükleme bağlantısıyla).

<img src="docs/screenshots/tr/cleanup.png" width="49%" alt=""> <img src="docs/screenshots/tr/privacy.png" width="49%" alt="">

#### Gizlilik (isteğe bağlı, varsayılan kapalı)
Reklam kimliği, uyarlanmış deneyimler, etkinlik geçmişi, tanılama verisi seviyesi
(Home/Pro'da en düşük seviyenin "Gerekli" olduğunu dürüstçe söyler), DiagTrack servisi,
telemetri görevleri. Gizlilik ayarları bilgisayarı hızlandırmaz; uygulama bunu da yazar.

#### Profiller
**Dengeli**, **Oyun**, **Düşük donanım** ve **Gizlilik**. Profil yalnızca **önerir**:
listeyi görür, istemediğinizin işaretini kaldırır, sonra uygularsınız. İsterseniz önce
sistem geri yükleme noktası oluşturulur. Seçimler dosyaya aktarılıp başka bilgisayarda
içe aktarılabilir.

<img src="docs/screenshots/tr/profiles.png" width="49%" alt=""> <img src="docs/screenshots/tr/profiles-confirm.png" width="49%" alt="">

#### Geri Al
Yapılan her değişiklik, eski değeriyle birlikte listelenir. Tek tek veya **tümünü tek
tıkla** geri alın. Geri alınamayan tek işlem temizliktir ve uygulama bunu her seferinde söyler.

<img src="docs/screenshots/tr/undo.png" width="49%" alt=""> <img src="docs/screenshots/tr/settings.png" width="49%" alt="">

#### Ayrıca
Türkçe / İngilizce, açık / koyu tema (Windows'u takip eder), klavyeyle gezinme, yüksek DPI,
eski ekran kartlarında **yazılım çizimine otomatik geçiş**, tanılama raporu, çökme
penceresi, güncelleme bildirimi ve komut satırı aracı.

<img src="docs/screenshots/tr/dark-overview.png" width="49%" alt=""> <img src="docs/screenshots/tr/dark-performance.png" width="49%" alt="">

<sub>Ekran görüntüleri tanıtım verileriyle (örnek bir dizüstü bilgisayar) alınmıştır.</sub>

### Kurulum

1. [Sürümler](https://github.com/BagwelPower/PwR-OptiCore/releases/latest) sayfasından
   `PwR-OptiCore-<sürüm>-setup.exe` dosyasını indirin.
2. Çalıştırın. Uygulama sistem ayarlarını değiştirdiği için yönetici izni ister.
3. Başlat menüsünden **PwR OptiCore**'u açın.

Kurulum istemeyenler için taşınabilir bir zip de yayınlanır. Her sürümde dosyaların
SHA-256 özetleri `SHA256SUMS.txt` içindedir.

> **Not:** Kurulum dosyası henüz dijital olarak imzalı değildir; Windows SmartScreen
> "Windows bilgisayarınızı korudu" diyebilir. *Ek bilgi → Yine de çalıştır* ile devam
> edebilirsiniz. İndirdiğiniz dosyanın özetini `SHA256SUMS.txt` ile karşılaştırabilirsiniz.

**Sistem gereksinimleri:** Windows 10 sürüm 1607 veya üstü ya da Windows 11, 64 bit.

### Güncellemeler

Uygulama açılışta (Ayarlar'dan kapatılabilir) GitHub'daki herkese açık sürüm listesine
bakar. Yeni sürüm varsa üstte bir bant çıkar; **İndir** kurulum dosyasını tarayıcınızda açar.
Hiçbir şey sizden habersiz indirilmez veya kurulmaz. Üzerine kurmak ayarlarınızı ve geri
alma geçmişinizi korur. *Ayarlar → Güncellemeler → Güncellemeleri denetle* ile elle de
denetleyebilirsiniz.

### Kaldırma

*Ayarlar → Uygulamalar* veya Denetim Masası'ndan kaldırın. Kaldırma sırasında
**"tüm değişiklikler geri alınsın mı?"** diye sorulur (önerilir). Uygulama açıksa kapatmanız
istenir; geri alma başarısız olursa kaldırma durdurulur, böylece değişikliklerinizi geri
alacak program silinmez. Haftalık temizlik görevi her durumda kaldırılır.

### Güvenlik ve geri alma nasıl çalışır?

- **Önce kayıt, sonra değişiklik.** Her değişikliğin eski değeri
  `%ProgramData%\PwR-OptiCore\journal\` altına yazılıp diske işlenir; kayıt yazılamazsa
  değişiklik yapılmaz.
- **Yarıda kalanlar geri alınır.** Bir ayar birden fazla değer değiştiriyorsa ve hata
  olursa yapılanlar hemen geri alınır; elektrik kesilmesi gibi durumlarda bir sonraki
  açılışta geri alınır.
- **Sistem geri yükleme noktası** toplu uygulamadan önce isteğe bağlı ek bir katmandır.
- **Dokunulmayanlar:** Windows Update, Windows Defender / Güvenlik, güvenlik duvarı, UAC,
  sürücü imzalama, hosts dosyası ve System32 içindeki dosyalar. Bunları kapatan ya da
  zayıflatan hiçbir özellik yoktur.
- Her ayar Windows sürümünüze ve **edisyonunuza** (Home/Pro/Enterprise) göre denetlenir;
  desteklenmeyen ayar gri ve gerekçesiyle gösterilir.
- Veri klasörü yalnızca yöneticiler tarafından değiştirilebilir; başka biri tarafından
  önceden oluşturulmuş güvenilmez klasörler karantinaya alınır.

### Gizlilik

Telemetri ve analiz yoktur. İnternete giden tek bağlantı güncelleme denetimidir: GitHub'daki
herkese açık sürüm listesi Windows'un kendi HTTPS bağlantısıyla okunur ve bilgisayarınız
hakkında hiçbir bilgi gönderilmez. Kapatmak için *Ayarlar → Güncellemeler*.

### Bilerek eklenmeyenler

| İstek | Neden yok |
|---|---|
| "RAM temizleyici" | Windows boş belleği önbellek olarak kullanır. Zorla boşaltmak programların diskten yeniden yüklenmesine ve **yavaşlamaya** yol açar. Bunun yerine bellekte gereksiz duran programları durdurmanızı sağlıyoruz. |
| Kayıt defteri temizleyici | Ölçülebilir bir hız kazancı yoktur, bir şeyleri bozma riski vardır. |
| "İnternet hızlandırıcı" / TCP ayar paketleri | Modern Windows bunları kendisi ayarlar; elle değiştirmek çoğu zaman zarar verir. |
| Prefetch / Superfetch silme, sayfa dosyasını kapatma | Açılışı ve programları yavaşlatır, bellek yetmediğinde çökmelere yol açar. |
| Windows Update / Defender'ı kapatma | Bilgisayarınızı savunmasız bırakır. |

### Sık sorulan sorular

**Zayıf bir bilgisayarı hızlandırır mı?**
Bilgisayarın neden yavaş olduğuna bağlı. En büyük kazanç genellikle başlangıç
programlarını ve arka planda boşuna duran programları kapatmaktan gelir: açılış kısalır,
boştaki bellek kullanımı düşer. Görsel efektleri kapatmak zayıf ekran kartlarında arayüzü
akıcılaştırır. Ama mekanik disk (HDD), 4 GB ve altı bellek veya çok eski bir işlemci
yazılımla düzeltilemez; uygulama bunu da söyler. Etkiyi önce/sonra raporuyla ölçebilirsiniz.

**Sistem geri yükleme noktası neden oluşturuluyor?**
Asıl güvence uygulamanın kendi kaydıdır. Geri yükleme noktası, uygulama silinse veya
Windows açılmasa bile Windows'un kendi aracıyla geri dönebilmeniz için ek bir emniyettir.
Profiller sayfasında işaretini kaldırarak kapatabilirsiniz. Windows 24 saatte bir nokta
oluşturmaya izin verir; Sistem Koruması kapalıysa uygulama bunu söyler.

**Antivirüsüm uyarı verirse?**
Uygulama yönetici izniyle sistem ayarlarını değiştirdiği için bazı güvenlik yazılımları
temkinli davranabilir. Kaynak kodun tamamı bu depodadır ve sürümler GitHub Actions'ta
açıkça derlenir.

**Bir sorun buldum.**
*Ayarlar → Hakkında → Tanılama raporunu kaydet* ile bir rapor oluşturun, içeriğine bakın ve
[yeni bir konu](https://github.com/BagwelPower/PwR-OptiCore/issues/new/choose) açarak ekleyin.
Güvenlik açıklarını lütfen [SECURITY.md](SECURITY.md)'deki gibi gizli bildirin.

### Komut satırı

`pwr-opticore-cli.exe` aynı kuralları (önce kayıt, geri alma, onay, tek seferde tek örnek)
kullanır. Sistemi değiştiren komutlar yönetici olarak açılmış bir terminal ister.

```bat
pwr-opticore-cli analyze
pwr-opticore-cli list
pwr-opticore-cli apply performance.game_mode power.high_performance
pwr-opticore-cli profile gaming --restore-point
pwr-opticore-cli startup disable OneDrive
pwr-opticore-cli cleanup run --target=user-temp,browser-cache
pwr-opticore-cli revert --all
```

Tüm komutlar için: `pwr-opticore-cli help`.

### Lisans

[MIT](LICENSE) © BagwelPower. Ücretsizdir; kaynak kodu bu depodadır.

---

## English

### Why PwR OptiCore?

Most "PC boosters" show big numbers but do nothing useful or even harm the computer.
PwR OptiCore follows four rules:

| | |
|---|---|
| 📏 **Measure, then apply** | Boot time, memory, startup items and services are measured before a change and after a restart, so you see the difference yourself. |
| ↩️ **Everything is reversible** | No setting is changed before its previous value is saved to disk. Undo one change or all of them with one click; anything interrupted is rolled back at the next start. |
| 🔍 **Transparent** | Every option says what it does, how risky it is and what it can break, with technical details (registry paths, services) under *Details*. All of it is documented with sources in [docs/TWEAKS.md](docs/TWEAKS.md). |
| 🚫 **No placebo** | Tweaks without a proven effect are not included (see below). |

The app itself is kept light: it only runs when you open it, installs no always-running background service and sends no telemetry.

### Features

- **Overview and health check:** hardware, Windows version and edition, current usage,
  boot times from the Windows Event Log, a recommended profile with reasons; disk health
  reported by Windows, free space, HDD, slow boot, too many startup programs, days without a
  restart, Windows 10 end of support — each with a button to the page that helps.
- **Memory:** the programs using the most memory, which of them start with Windows, and
  concrete advice. No "RAM cleaner" (see below).
- **Startup manager:** Run keys and Startup folders, turned off **the way Task Manager does
  it** (nothing deleted); plus the **scheduled tasks and services other programs install**,
  which Task Manager does not show. Windows Security, antivirus products and browser updaters
  are protected.
- **Performance:** High / Ultimate Performance power plans (with a battery warning on
  laptops), Game Mode, Game DVR, background Store apps, visual effects, Edge preloading and
  background mode, Widgets / News and interests.
- **Cleanup:** temp files, thumbnail cache, error reports, **browser caches** (never cookies,
  logins or history; open browsers are skipped), **shader caches**, Recycle Bin; size shown
  and confirmed first. Optional weekly automatic cleanup. Removal of preinstalled Store apps
  from a reviewed list.
- **Privacy (optional, off by default):** advertising ID, tailored experiences, activity
  history, diagnostic data level (honest about Home/Pro), DiagTrack, telemetry tasks.
- **Profiles:** Balanced, Gaming, Low-end hardware, Privacy — they only **suggest**; you
  review the list before anything is applied. Optional restore point; export/import.
- **Undo:** every change listed with its previous value; undo one or all.
- Turkish / English, light / dark theme, keyboard navigation, high DPI, automatic software
  rendering on old graphics cards, diagnostic report, update notification, command-line tool.

<img src="docs/screenshots/en/overview-health.png" width="49%" alt=""> <img src="docs/screenshots/en/startup-background.png" width="49%" alt="">
<img src="docs/screenshots/en/performance-background.png" width="49%" alt=""> <img src="docs/screenshots/en/cleanup.png" width="49%" alt="">
<img src="docs/screenshots/en/profiles.png" width="49%" alt=""> <img src="docs/screenshots/en/undo.png" width="49%" alt="">
<img src="docs/screenshots/en/privacy.png" width="49%" alt=""> <img src="docs/screenshots/en/dark-settings.png" width="49%" alt="">

<sub>Screenshots taken with demo data (a typical laptop).</sub>

### Install

Download `PwR-OptiCore-<version>-setup.exe` from the
[latest release](https://github.com/BagwelPower/PwR-OptiCore/releases/latest) and run it
(administrator rights are needed because the app changes system settings). A portable zip
is published too; `SHA256SUMS.txt` lists the checksums.

> The installer is not code-signed yet, so SmartScreen may warn. Choose
> *More info → Run anyway*, and compare the file's checksum with `SHA256SUMS.txt`.

**Requirements:** Windows 10 version 1607 or later, or Windows 11, 64-bit.

**Updates:** at start-up (can be turned off) the public release list on GitHub is checked;
a banner offers the new version and *Download* opens the installer link in your browser.
Nothing is downloaded or installed without you.

**Uninstall:** you are asked whether every change should be undone first (recommended).

### Safety

Journal first, change second; automatic rollback on errors and after crashes; optional
restore point. Never touched: Windows Update, Windows Defender / Security, firewall, UAC,
driver signing, the hosts file and files in System32. Each option checks the Windows version
**and edition** and is greyed out with the reason when it does not apply.

### Privacy

No telemetry, no analytics. The update check (an HTTPS request to the public GitHub
release list through Windows' own WinHTTP) is the only network access; nothing about the
computer is sent.

### Deliberately not included

RAM cleaners (Windows uses free memory as cache; forcing it free makes things slower),
registry cleaners, "internet boosters" / TCP tweak packs, deleting Prefetch, turning off
the page file, and turning off Windows Update or Defender.

### Command line

`pwr-opticore-cli.exe` follows the same rules as the app; commands that change the system
need an administrator terminal. Run `pwr-opticore-cli help` for every command.

### Reporting problems

Save a report with *Settings → About → Save diagnostic report*, look at it, and attach it to a
[new issue](https://github.com/BagwelPower/PwR-OptiCore/issues/new/choose). Please report
security problems privately as described in [SECURITY.md](SECURITY.md).

### For developers

Build instructions, architecture and translation workflow: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).
Every tweak with sources: [docs/TWEAKS.md](docs/TWEAKS.md). Project rules (Turkish):
[docs/PROJE.md](docs/PROJE.md). Changes: [CHANGELOG.md](CHANGELOG.md).

### License

[MIT](LICENSE) © BagwelPower.
