# Yayın güvenliği / Release security

Her klonda Bash (Windows için Git Bash) ve [Gitleaks 8.30.1](https://github.com/gitleaks/gitleaks/releases/tag/v8.30.1) kur. İndirme özetini doğrula. Betikleri incele. Mevcut hook varsa üzerine yazmadan kontrolleri birleştir.

In each full clone, review the hooks, put Gitleaks on PATH and run these commands in Bash. Integrate with any existing hooks before changing their path.

```bash
git config --local core.hooksPath .githooks
bash scripts/check-secrets.sh all
```

**Zorunlu adımlar / Required checks**

1. Commit öncesi dosyaları tek tek seç. E-posta gizliliği için GitHub noreply adresini kullan. Review staged files, commit messages, author addresses, screenshots and logs. Keep OAuth JSON, refresh tokens, passwords and signing keys outside the checkout. Use only empty values in examples.
2. Push öncesi hook açık olmalı. Her sürüm ve etiket öncesi tam geçmiş taramasını tekrar çalıştır. Run the full scan above before tagging or releasing. Hooks check staged changes and outgoing commits locally. Web edits and other clones can bypass them. Enable GitHub secret scanning and push protection where available.
3. Paketleri yayımlamadan önce ayrı bir geçici dizinde aç. Check archive filenames, DEX, resources, installer payloads and readable binary strings locally. Run `gitleaks dir --redact=100 --no-banner EXTRACTED_DIRECTORY` on extracted files. Git scanning alone misses binary content. Never upload private material to a scanner.
4. Hata veya bulguda yayını durdur. Stop on errors or findings. Review locally with redaction. Report only the file, commit and category privately. Never paste a secret in an issue. If exposed, have the owner revoke or rotate it promptly before coordinating cleanup.
