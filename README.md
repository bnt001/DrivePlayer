<p align="center"><img src="assets/drive-player.png" width="88" alt="Drive Player"></p>

<h1 align="center">Drive Player</h1>

<p align="center">Google Drive ve bilgisayar klasörlerindeki müzikler için Rust ile yazılmış hafif bir Windows oynatıcı.</p>

<p align="center"><a href="https://github.com/bnt001/DrivePlayer/releases/latest">Son sürüm</a> · <a href="KULLANIM.txt">Kullanım kılavuzu</a> · <a href="LICENSE">MIT lisansı</a></p>

## İndir

Windows 10 ve 11, x64.

| Seçenek | Kullanım |
| --- | --- |
| [EXE kurucu](https://github.com/bnt001/DrivePlayer/releases/latest/download/Drive_Player_Setup_x64.exe) | En küçük paket. Kurulum sihirbazını aç ve Başlat menüsünden Drive Player’ı çalıştır. |
| [Taşınabilir ZIP](https://github.com/bnt001/DrivePlayer/releases/latest/download/Drive_Player_Portable_x64.zip) | ZIP’i ayıkla ve `DrivePlayer.exe` dosyasını aç. |
| [PowerShell kurucusu](https://github.com/bnt001/DrivePlayer/releases/latest/download/install.ps1) | Betiği indir ve içeriğini incele. PowerShell’de `./install.ps1` ile son kurucuyu indirir, SHA-256 özetini doğrular ve sihirbazı açar. |
| [SHA-256 özetleri](https://github.com/bnt001/DrivePlayer/releases/latest/download/SHA256SUMS.txt) | İndirdiğin dosyayı sürümle karşılaştır. |

Eski özel depodan kurulan sürümden geçerken açık sürümün EXE kurucusunu bir kez çalıştır. Aynı Windows kullanıcısında kitaplık ve ayarlar korunur. Sonraki sürümlere **Ayarlar → Güncellemeler** üzerinden geçebilirsin.

## Oynatıcı

- **Kitaplık** · Bilgisayar ve Drive klasörleri, arama, favoriler ve kaydedilen parça sırası
- **Çalma sırası** · Sıradakileri sürükleyerek değiştir, karıştırmayı ve tekrar modunu seç
- **Oynatma** · Windows görev çubuğu önizlemesinden kontrol, medya tuşları, isteğe bağlı 5 saniyelik geçiş, sistem tepsisi
- **Dosya işlemleri** · Drive’a parça yükle, parça veya klasör indir, doğrudan ses dosyası bağlantısından ekle
- **Görünüm** · Türkçe ve İngilizce arayüz, 10 hazır tema ve özel renkler

![Drive Player’da örnek müzik kitaplığı](docs/library.png)

![Drive Player’ın tema ayarları](docs/themes.png)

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

Drive Player is a lightweight Rust music player for local and Google Drive folders. It supports favorites, editable queues, Windows media keys, crossfade, custom themes, direct audio links and in-app updates. Use the **EXE**, **portable ZIP** or **PowerShell** option above. The [user guide](KULLANIM.txt) includes English setup instructions.
