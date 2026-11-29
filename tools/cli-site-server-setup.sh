#!/bin/sh
# One-time setup of cli.voxelport.in on the Oracle server. Run there as root:  sudo sh cli-site-server-setup.sh
# Safe to run again.
set -e

install -d -m 755 -o ubuntu -g ubuntu /srv/voxelport-cli

# Its own certificate, renewed by the same daily timer as the others (DNS-01, so no port 80).
cat > /etc/voxelport/hooks/cli.sh <<'EOF'
#!/bin/sh
set -e
C=/etc/voxelport/lego/certificates/cli.voxelport.in
install -d -m 0750 -o root -g caddy /etc/caddy/tls-cli
install -m 0640 -o root -g caddy $C.key /etc/caddy/tls-cli/privkey.pem
install -m 0644 -o root -g caddy $C.crt /etc/caddy/tls-cli/fullchain.pem
systemctl try-reload-or-restart caddy || true
EOF
chmod 755 /etc/voxelport/hooks/cli.sh
grep -q 'domains cli.voxelport.in' /etc/voxelport/lego-renew.sh ||
    echo 'lg --domains cli.voxelport.in --deploy-hook /etc/voxelport/hooks/cli.sh' >> /etc/voxelport/lego-renew.sh
/etc/voxelport/lego-renew.sh 2>&1 | grep -iE "error|server responded|skip renewal" | tail -6
/etc/voxelport/hooks/cli.sh

if ! grep -q '^https://cli.voxelport.in' /etc/caddy/Caddyfile; then
    cp -a /etc/caddy/Caddyfile /etc/caddy/Caddyfile.before-cli
    cat >> /etc/caddy/Caddyfile <<'EOF'

https://cli.voxelport.in {
	tls /etc/caddy/tls-cli/fullchain.pem /etc/caddy/tls-cli/privkey.pem
	encode zstd gzip
	header {
		Strict-Transport-Security "max-age=31536000"
		X-Content-Type-Options nosniff
		Referrer-Policy no-referrer
		Cache-Control no-cache
	}
	root * /srv/voxelport-cli
	@scripts path /install.sh /install.ps1 /SHA256SUMS
	header @scripts Content-Type "text/plain; charset=utf-8"
	file_server
}
EOF
    if ! caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile >/dev/null 2>&1; then
        cp -a /etc/caddy/Caddyfile.before-cli /etc/caddy/Caddyfile
        echo "Caddyfile did not validate; left as it was" >&2
        exit 1
    fi
    systemctl reload caddy
fi
echo "caddy: $(systemctl is-active caddy)"
