package com.fastfiles

import android.Manifest
import android.animation.ObjectAnimator
import android.animation.PropertyValuesHolder
import android.animation.ValueAnimator
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.StatFs
import android.provider.Settings
import android.view.View
import android.view.animation.AccelerateDecelerateInterpolator
import android.widget.Button
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import com.fastfiles.service.UsbFileService

class MainActivity : AppCompatActivity() {

    private lateinit var statusBadge: TextView
    private lateinit var orbHalo: View
    private lateinit var orbCore: View
    private lateinit var orbIcon: ImageView
    private lateinit var heroTitle: TextView
    private lateinit var heroSubtitle: TextView
    private lateinit var storageValue: TextView
    private lateinit var storageBar: ProgressBar
    private lateinit var primaryActionBtn: Button
    private lateinit var storagePermBadge: TextView
    private lateinit var notifPermBadge: TextView
    private lateinit var batteryPermBadge: TextView
    private lateinit var footerText: TextView

    private var pulseAnimator: ObjectAnimator? = null
    private val uiHandler = Handler(Looper.getMainLooper())
    private val statusTicker = object : Runnable {
        override fun run() {
            refreshStatus()
            uiHandler.postDelayed(this, 1500L)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        WindowCompat.setDecorFitsSystemWindows(window, false)
        setContentView(R.layout.activity_main)

        val rootContainer = findViewById<LinearLayout>(R.id.rootContainer)
        val density = resources.displayMetrics.density
        val padH = (20 * density).toInt()
        val padTopBase = (18 * density).toInt()
        val padBottomBase = (24 * density).toInt()

        ViewCompat.setOnApplyWindowInsetsListener(rootContainer) { v, insets ->
            val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars())
            v.setPadding(padH, bars.top + padTopBase, padH, bars.bottom + padBottomBase)
            insets
        }

        statusBadge = findViewById(R.id.statusBadge)
        orbHalo = findViewById(R.id.orbHalo)
        orbCore = findViewById(R.id.orbCore)
        orbIcon = findViewById(R.id.orbIcon)
        heroTitle = findViewById(R.id.heroTitle)
        heroSubtitle = findViewById(R.id.heroSubtitle)
        storageValue = findViewById(R.id.storageValue)
        storageBar = findViewById(R.id.storageBar)
        primaryActionBtn = findViewById(R.id.primaryActionBtn)
        storagePermBadge = findViewById(R.id.storagePermBadge)
        notifPermBadge = findViewById(R.id.notifPermBadge)
        batteryPermBadge = findViewById(R.id.batteryPermBadge)
        footerText = findViewById(R.id.footerText)

        footerText.text = "100% private USB cable · Zero cloud · Android ${Build.VERSION.RELEASE}"

        primaryActionBtn.setOnClickListener {
            if (!hasAllFilesAccess()) {
                requestAllFilesAccess()
            } else if (UsbFileService.isRunning) {
                stopAgentService()
            } else {
                startAgentService()
            }
        }

        findViewById<View>(R.id.rowStoragePerm).setOnClickListener {
            requestAllFilesAccess()
        }
        findViewById<View>(R.id.rowNotifPerm).setOnClickListener {
            requestNotificationPermission()
        }
        findViewById<View>(R.id.rowBatteryPerm).setOnClickListener {
            requestIgnoreBatteryOptimizations()
        }

        if (hasAllFilesAccess() && !UsbFileService.isRunning) {
            startAgentService()
        }
        refreshStatus()
    }

    override fun onResume() {
        super.onResume()
        if (hasAllFilesAccess() && !UsbFileService.isRunning) {
            startAgentService()
        }
        refreshStatus()
        uiHandler.removeCallbacks(statusTicker)
        uiHandler.postDelayed(statusTicker, 1500L)
    }

    override fun onPause() {
        uiHandler.removeCallbacks(statusTicker)
        pulseAnimator?.cancel()
        super.onPause()
    }

    private fun hasAllFilesAccess(): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Environment.isExternalStorageManager()
        } else {
            true
        }

    private fun hasNotificationPermission(): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            ContextCompat.checkSelfPermission(
                this,
                Manifest.permission.POST_NOTIFICATIONS
            ) == PackageManager.PERMISSION_GRANTED
        } else {
            true
        }

    private fun isBatteryUnrestricted(): Boolean {
        val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
        return pm.isIgnoringBatteryOptimizations(packageName)
    }

    private fun requestAllFilesAccess() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && !Environment.isExternalStorageManager()) {
            val appIntent = Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION).apply {
                data = Uri.parse("package:$packageName")
            }
            runCatching { startActivity(appIntent) }.onFailure {
                runCatching { startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION)) }
            }
        }
    }

    private fun requestNotificationPermission() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && !hasNotificationPermission()) {
            ActivityCompat.requestPermissions(
                this,
                arrayOf(Manifest.permission.POST_NOTIFICATIONS),
                100
            )
        }
    }

    private fun requestIgnoreBatteryOptimizations() {
        if (!isBatteryUnrestricted()) {
            val intent = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS).apply {
                data = Uri.parse("package:$packageName")
            }
            runCatching { startActivity(intent) }.onFailure {
                runCatching { startActivity(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)) }
            }
        }
    }

    private fun startAgentService() {
        val intent = Intent(this, UsbFileService::class.java)
        ContextCompat.startForegroundService(this, intent)
        uiHandler.postDelayed({ refreshStatus() }, 250L)
    }

    private fun stopAgentService() {
        val intent = Intent(this, UsbFileService::class.java).apply {
            action = UsbFileService.ACTION_STOP
        }
        startService(intent)
        uiHandler.postDelayed({ refreshStatus() }, 250L)
    }

    private fun refreshStatus() {
        val filesOk = hasAllFilesAccess()
        val notifOk = hasNotificationPermission()
        val batteryOk = isBatteryUnrestricted()
        val running = UsbFileService.isRunning
        val connected = UsbFileService.isMacConnected()

        // Storage metrics
        runCatching {
            val stat = StatFs(Environment.getExternalStorageDirectory().absolutePath)
            val totalGb = (stat.totalBytes / 1_000_000_000.0)
            val freeGb = (stat.availableBytes / 1_000_000_000.0)
            val usedPct = (((totalGb - freeGb) / totalGb) * 100.0).toInt().coerceIn(0, 100)
            storageValue.text = "${freeGb.toInt()} GB free of ${totalGb.toInt()} GB"
            storageBar.progress = usedPct
        }

        // Permission badges
        styleBadge(storagePermBadge, if (filesOk) "✓ Done" else "Grant", filesOk, "#FBBF24")
        styleBadge(notifPermBadge, if (notifOk) "✓ Done" else "Allow", notifOk, "#FBBF24")
        styleBadge(batteryPermBadge, if (batteryOk) "✓ Done" else "Allow", batteryOk, "#38BDF8")

        // Hero status + orb accent
        when {
            !filesOk -> {
                setHeroState(
                    badge = "SETUP",
                    badgeColor = "#FBBF24",
                    badgeBg = "#2E2514",
                    accent = "#FBBF24",
                    halo = "#1AFBBF24",
                    title = "Grant File Access",
                    subtitle = "Allow access so your Mac can browse photos, videos & downloads.",
                    pulse = false
                )
                primaryActionBtn.text = "Grant All Files Access"
                primaryActionBtn.setBackgroundResource(R.drawable.bg_btn_primary)
                primaryActionBtn.setTextColor(Color.WHITE)
            }
            connected -> {
                setHeroState(
                    badge = "CONNECTED",
                    badgeColor = "#38BDF8",
                    badgeBg = "#112438",
                    accent = "#38BDF8",
                    halo = "#2638BDF8",
                    title = "Connected to Mac",
                    subtitle = "High-speed USB link is active and transferring privately.",
                    pulse = true
                )
                primaryActionBtn.text = "Pause USB Bridge"
                primaryActionBtn.setBackgroundResource(R.drawable.bg_btn_secondary)
                primaryActionBtn.setTextColor(Color.parseColor("#E2E8F0"))
            }
            running -> {
                setHeroState(
                    badge = "READY",
                    badgeColor = "#34D399",
                    badgeBg = "#102820",
                    accent = "#34D399",
                    halo = "#1F34D399",
                    title = "Ready for USB",
                    subtitle = "Plug into your Mac and open CableBridge to start moving files.",
                    pulse = true
                )
                primaryActionBtn.text = "Pause USB Bridge"
                primaryActionBtn.setBackgroundResource(R.drawable.bg_btn_secondary)
                primaryActionBtn.setTextColor(Color.parseColor("#E2E8F0"))
            }
            else -> {
                setHeroState(
                    badge = "PAUSED",
                    badgeColor = "#94A3B8",
                    badgeBg = "#1A2232",
                    accent = "#64748B",
                    halo = "#1464748B",
                    title = "Bridge Paused",
                    subtitle = "Tap Start USB Bridge to accept connections from your Mac.",
                    pulse = false
                )
                primaryActionBtn.text = "Start USB Bridge"
                primaryActionBtn.setBackgroundResource(R.drawable.bg_btn_primary)
                primaryActionBtn.setTextColor(Color.WHITE)
            }
        }
    }

    private fun styleBadge(view: TextView, label: String, granted: Boolean, pendingColor: String) {
        view.text = label
        val textHex = if (granted) "#34D399" else pendingColor
        val bgHex = if (granted) "#102820" else "#1D2433"
        view.setTextColor(Color.parseColor(textHex))
        (view.background as? GradientDrawable)?.setColor(Color.parseColor(bgHex))
    }

    private fun setHeroState(
        badge: String,
        badgeColor: String,
        badgeBg: String,
        accent: String,
        halo: String,
        title: String,
        subtitle: String,
        pulse: Boolean
    ) {
        statusBadge.text = badge
        statusBadge.setTextColor(Color.parseColor(badgeColor))
        (statusBadge.background as? GradientDrawable)?.setColor(Color.parseColor(badgeBg))

        heroTitle.text = title
        heroSubtitle.text = subtitle

        val accentInt = Color.parseColor(accent)
        orbIcon.imageTintList = ColorStateList.valueOf(accentInt)
        (orbCore.background as? GradientDrawable)?.setStroke(
            (2 * resources.displayMetrics.density).toInt(),
            accentInt
        )
        (orbHalo.background as? GradientDrawable)?.setColor(Color.parseColor(halo))

        if (pulse) {
            if (pulseAnimator == null || !pulseAnimator!!.isRunning) {
                pulseAnimator = ObjectAnimator.ofPropertyValuesHolder(
                    orbHalo,
                    PropertyValuesHolder.ofFloat(View.SCALE_X, 0.92f, 1.12f),
                    PropertyValuesHolder.ofFloat(View.SCALE_Y, 0.92f, 1.12f),
                    PropertyValuesHolder.ofFloat(View.ALPHA, 0.55f, 1f)
                ).apply {
                    duration = 1900L
                    repeatMode = ValueAnimator.REVERSE
                    repeatCount = ValueAnimator.INFINITE
                    interpolator = AccelerateDecelerateInterpolator()
                    start()
                }
            }
        } else {
            pulseAnimator?.cancel()
            orbHalo.scaleX = 1f
            orbHalo.scaleY = 1f
            orbHalo.alpha = 0.7f
        }
    }
}
