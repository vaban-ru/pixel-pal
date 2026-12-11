package ru.vaban.pixelpal.net

import android.content.Context
import android.net.Uri
import android.net.wifi.WifiManager
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import org.json.JSONObject
import ru.vaban.pixelpal.model.DiscoveredPc
import ru.vaban.pixelpal.model.QrPairData
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.SocketTimeoutException

object LanDiscovery {
    const val UDP_PORT = 47832
    private const val PROBE_MSG = "PIXELPAL_DISCOVER"

    private val _pcs = MutableStateFlow<List<DiscoveredPc>>(emptyList())
    val pcs: StateFlow<List<DiscoveredPc>> = _pcs.asStateFlow()

    private var scanJob: Job? = null

    fun start(context: Context, scope: CoroutineScope) {
        if (scanJob?.isActive == true) return
        val appCtx = context.applicationContext
        scanJob = scope.launch(Dispatchers.IO) {
            val wifiMgr = appCtx.getSystemService(Context.WIFI_SERVICE) as? WifiManager
            val lock = try {
                wifiMgr?.createMulticastLock("pixel_pal_discovery")?.apply {
                    setReferenceCounted(false)
                    acquire()
                }
            } catch (_: Throwable) {
                null
            }

            var sock: DatagramSocket? = null
            try {
                sock = DatagramSocket(null).apply {
                    reuseAddress = true
                    broadcast = true
                    try {
                        bind(InetSocketAddress(UDP_PORT))
                    } catch (_: Throwable) {
                        bind(InetSocketAddress(0))
                    }
                    soTimeout = 450
                }

                val map = LinkedHashMap<String, DiscoveredPc>()
                val buf = ByteArray(1024)
                var lastProbe = 0L

                while (isActive) {
                    val now = System.currentTimeMillis()
                    if (now - lastProbe >= 1800L) {
                        lastProbe = now
                        sendProbe(sock)
                    }

                    try {
                        val pkt = DatagramPacket(buf, buf.size)
                        sock.receive(pkt)
                        val text = String(pkt.data, 0, pkt.length, Charsets.UTF_8).trim()
                        val host = pkt.address?.hostAddress ?: continue
                        val parsed = parseBeacon(host, text, now)
                        if (parsed != null) {
                            map["$host:${parsed.port}"] = parsed
                            _pcs.value = map.values
                                .sortedByDescending { it.lastSeenMs }
                                .toList()
                        }
                    } catch (_: SocketTimeoutException) {
                    } catch (_: Throwable) {
                        delay(200)
                    }

                    // Expire stale PCs after 12s
                    val cutoff = System.currentTimeMillis() - 12_000L
                    val before = map.size
                    map.entries.removeAll { it.value.lastSeenMs < cutoff }
                    if (map.size != before) {
                        _pcs.value = map.values.sortedByDescending { it.lastSeenMs }.toList()
                    }
                }
            } catch (_: Throwable) {
            } finally {
                try {
                    sock?.close()
                } catch (_: Throwable) {
                }
                try {
                    if (lock?.isHeld == true) lock.release()
                } catch (_: Throwable) {
                }
            }
        }
    }

    fun stop() {
        scanJob?.cancel()
        scanJob = null
    }

    private fun sendProbe(sock: DatagramSocket) {
        try {
            val data = PROBE_MSG.toByteArray(Charsets.UTF_8)
            val pkt = DatagramPacket(
                data,
                data.size,
                InetAddress.getByName("255.255.255.255"),
                UDP_PORT,
            )
            sock.send(pkt)
        } catch (_: Throwable) {
        }
    }

    private fun parseBeacon(host: String, text: String, now: Long): DiscoveredPc? {
        return try {
            val obj = JSONObject(text)
            if (obj.optString("app") != "pixel-pal") return null
            DiscoveredPc(
                host = host,
                port = obj.optInt("wsPort", 47831),
                pcName = obj.optString("pcName", host),
                skinName = obj.optString("skinName", "Clawd"),
                paired = obj.optBoolean("paired", false),
                lastSeenMs = now,
            )
        } catch (_: Throwable) {
            null
        }
    }

    fun parseQrUri(raw: String): QrPairData? {
        return try {
            val uri = Uri.parse(raw.trim())
            if (uri.scheme != "pixelpal" || uri.host != "pair") return null
            val hostsParam = uri.getQueryParameter("hosts")
                ?: uri.getQueryParameter("host")
                ?: return null
            val hosts = hostsParam.split(",").map { it.trim() }.filter { it.isNotEmpty() }
            if (hosts.isEmpty()) return null
            val port = uri.getQueryParameter("port")?.toIntOrNull() ?: 47831
            val pin = uri.getQueryParameter("pin")?.filter { it.isDigit() }.orEmpty()
            if (pin.length != 6) return null
            val name = uri.getQueryParameter("name")?.takeIf { it.isNotBlank() } ?: hosts.first()
            QrPairData(hosts = hosts, port = port, pin = pin, pcName = name)
        } catch (_: Throwable) {
            null
        }
    }
}
