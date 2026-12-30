# A tiny web server for the Edge task: answers every request on 127.0.0.1:8123 and logs its first line to C:\cua\http.log.
$l = New-Object System.Net.Sockets.TcpListener([Net.IPAddress]::Loopback, 8123); $l.Start()
while ($true) {
    $c = $l.AcceptTcpClient(); $s = $c.GetStream(); $buf = New-Object byte[] 4096
    $n = $s.Read($buf, 0, 4096); $first = ([Text.Encoding]::ASCII.GetString($buf, 0, $n) -split "`r`n")[0]
    Add-Content C:\cua\http.log $first
    $body = [Text.Encoding]::ASCII.GetBytes('<html><body>kilat ok</body></html>')
    $h = [Text.Encoding]::ASCII.GetBytes("HTTP/1.1 200 OK`r`nContent-Type: text/html`r`nContent-Length: $($body.Length)`r`nConnection: close`r`n`r`n")
    $s.Write($h, 0, $h.Length); $s.Write($body, 0, $body.Length); $c.Close()
}
