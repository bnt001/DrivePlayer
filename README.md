<p align="center"><img src="assets/drive-player.png" width="88" alt="Drive Player"></p>

<h1 align="center">Drive Player</h1>

<p align="center">Google Drive ve bilgisayar klasörlerindeki müzikler için Rust ile yazılmış hafif bir Windows oynatıcı.</p>

<p align="center">A lightweight Windows music player for local folders and Google Drive, built with Rust.</p>

<p align="center"><a href="#indir">Türkçe</a> · <a href="#english">English</a> · <a href="https://github.com/bnt001/DrivePlayer/releases/latest">Windows x64</a> · <a href="https://github.com/bnt001/DrivePlayerMobile">Android</a> · <a href="KULLANIM.txt">Kılavuz / Guide</a></p>

![Drive Player’da örnek müzik kitaplığı / Sample library](docs/library.png)

## İndir

Windows 10 ve 11, x64.

| Seçenek | Kullanım |
| --- | --- |
| [EXE kurucu](https://github.com/bnt001/DrivePlayer/releases/latest/download/Drive_Player_Setup_x64.exe) | En küçük paket. Kurulum sihirbazını aç ve Başlat menüsünden Drive Player’ı çalıştır. |
| [Taşınabilir ZIP](https://github.com/bnt001/DrivePlayer/releases/latest/download/Drive_Player_Portable_x64.zip) | ZIP’i ayıkla ve `DrivePlayer.exe` dosyasını aç. |
| [PowerShell kurucusu](https://github.com/bnt001/DrivePlayer/releases/latest/download/install.ps1) | Betiği indir ve içeriğini incele. PowerShell’de `./install.ps1` ile son kurucuyu indirir, SHA-256 özetini doğrular ve sihirbazı açar. |
| [SHA-256 özetleri](https://github.com/bnt001/DrivePlayer/releases/latest/download/SHA256SUMS.txt) | İndirdiğin dosyayı sürümle karşılaştır. |

**Güncelleme** · Ayarlar → Güncellemeler → Güncellemeyi denetle. Yeni sürüm varsa notları oku ve **İndir ve güncelle** ile onayla. Oynatıcı kurucunun boyutunu ve SHA-256 özetini denetler. Windows paketleri imzasızdır.

## Oynatıcı

- **Kitaplık** · Bilgisayar ve Drive klasörleri, arama, favoriler ve kaydedilen parça sırası
- **Çalma sırası** · Sıradakileri sürükleyerek değiştir, karıştırmayı ve tekrar modunu seç
- **Oynatma** · Windows görev çubuğu önizlemesinden kontrol, medya tuşları, isteğe bağlı 5 saniyelik geçiş, sistem tepsisi
- **Dosya işlemleri** · Drive’a parça yükle, parça veya klasör indir, doğrudan ses dosyası bağlantısından ekle
- **Görünüm** · Türkçe ve İngilizce arayüz, 11 hazır tema ve özel renkler

**OLED Siyah** için Ayarlar → Görünüm’ü aç. Arka plan ve paneller tam siyahtır (`#000000`). Karıştırma ve tekrar etkinleşince düğmeler renklenir. Tekrar düğmesi kapalı → tüm liste → tek parça (**1**) sırasıyla geçiş yapar.

![OLED Siyah ve etkin oynatma düğmeleri / OLED Black and active playback controls](docs/oled.png)

*Drive Player 0.8.0 · Linux test ortamı / Linux test build*

<details>
<summary>Tema ayarları / Theme settings (OLED öncesi / before OLED)</summary>

![Görünüm / Appearance](docs/themes.png)

</details>

## Performans

0.6.1 ve 0.7.0 sürümlerinin ikisi de aynı Linux test ortamında, aynı kitaplık ve pencere boyutuyla ölçüldü. RAM değerleri toplam yerleşik belleği (RSS) gösterir.

| Ölçüm | 0.6.1 | 0.7.0 |
| --- | ---: | ---: |
| Linux release çalıştırılabilir dosyası | 12,71 MiB | 9,43 MiB |
| Boş kitaplık | 77,80 MiB | 75,05 MiB |
| Açık klasör, 24.000 kayıt | 94,43 MiB | 87,35 MiB |

Ekran kartı sürücüsü ve kitaplık boyutu Windows’taki bellek kullanımını etkiler.

## Google Drive’ı bağla

Google Drive for Desktop kullanıyorsan **Kaynaklar → Klasör seç** ile Dosya Gezgini’nde gördüğün müzik klasörünü ekleyebilirsin. Doğrudan Drive API ile bağlanmak için Google Cloud’da Drive API’yi etkinleştir, bir **Masaüstü OAuth istemcisi** oluştur ve istemci JSON’unu **Kaynaklar → Gelişmiş** üzerinden seç. Oynatma için okuma izni gerekir. İlk yüklemede Google yazma iznini ayrıca sorar. OAuth dosyanı kendi bilgisayarında tut.

**Bağlantıdan parça ekle** doğrudan HTTPS ses dosyası bağlantılarını özgün biçiminde kaydeder. Spotify ve YouTube paylaşım bağlantıları kaynak sayfasını açar. SoundCloud’da yayıncı indirmeye izin verdiyse kaynak sayfasında orijinal dosyayı indirip **Dosya seç** ile arşivine ekleyebilirsin.

## Kaynaktan derle

Windows’ta Rust stable ile MSVC araç zincirini kullan.

```powershell
cargo test --locked --target x86_64-pc-windows-msvc
cargo build --release --locked --target x86_64-pc-windows-msvc
```

GitHub Actions, Windows kurucusunu ve taşınabilir paketi üretir. Yerel NSIS kurulumu ve Drive yapılandırması [kullanım kılavuzunda](KULLANIM.txt) açıklanır.

Her sürüm için kullanıcıların göreceği yenilikleri `release-notes/vSÜRÜM.md` dosyasına sade dille yaz. GitHub Actions bu metni [GitHub Releases](https://github.com/bnt001/DrivePlayer/releases) sayfasına ekler.

**Lisans** · [MIT](LICENSE). DM Sans kendi [SIL Open Font License](assets/DM_Sans_OFL.txt) koşullarıyla dağıtılır. [Üçüncü taraf bildirimleri](installer/THIRD_PARTY_NOTICES.txt.gz) Windows paketlerine de eklenir.

## English

### Install on Windows 10 or 11 (x64)

[Download the installer](https://github.com/bnt001/DrivePlayer/releases/latest/download/Drive_Player_Setup_x64.exe) and launch Drive Player from Start. For a portable copy, [extract the ZIP](https://github.com/bnt001/DrivePlayer/releases/latest/download/Drive_Player_Portable_x64.zip) and open `DrivePlayer.exe`. Switch to English under **Ayarlar → Genel → Uygulama dili**.

The packages are unsigned. Compare your download with the [SHA-256 checksums](https://github.com/bnt001/DrivePlayer/releases/latest/download/SHA256SUMS.txt). You can also review and run the [PowerShell installer](https://github.com/bnt001/DrivePlayer/releases/latest/download/install.ps1) to verify the setup file automatically.

### Play your music

1. Open **Sources** and choose a local folder. Google Drive for Desktop folders work the same way. For direct Drive access, enable the Drive API in Google Cloud and select your desktop OAuth client JSON under **Sources → Advanced**. Keep this file private. Uploads require separate write permission.
2. Double-click a track, search your library, mark favorites or drag tracks in the play queue. Use media keys, taskbar controls or the optional five-second crossfade. Direct HTTPS audio links retain the original encoding.
3. Shuffle and repeat light up when active. Click repeat to cycle through off, all and one (**1**). Under **Settings → Appearance**, pick one of 11 presets including **OLED Black** (`#000000`), or customize your colors.

### Update and build

Open **Settings → Updates → Check for updates**. Review the release notes and choose **Download and install**. The official build checks stable GitHub releases and verifies the installer size and SHA-256 before launching it.

To build from source, use stable Rust and the Windows MSVC commands [above](#kaynaktan-derle). The release workflow runs tests and packages the installer and ZIP. Include plain-language Turkish and English notes in `release-notes/vVERSION.md` with each release.

[Android project](https://github.com/bnt001/DrivePlayerMobile) · [MIT license](LICENSE) · [DM Sans license](assets/DM_Sans_OFL.txt) · [Third-party notices](installer/THIRD_PARTY_NOTICES.txt.gz)
