package com.fastfiles

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.Settings
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import com.fastfiles.service.UsbFileService

class MainActivity : AppCompatActivity() {

    private lateinit var statusText: TextView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(48, 64, 48, 48)
        }

        val title = TextView(this).apply {
            text = "CableBridge"
            textSize = 22f
        }

        statusText = TextView(this).apply {
            textSize = 14f
            setPadding(0, 24, 0, 32)
        }

        val permBtn = Button(this).apply {
            text = "Grant All Files Access"
            setOnClickListener { requestAllFilesAccess() }
        }

        val startBtn = Button(this).apply {
            text = "Start USB Agent Service"
            setOnClickListener { startAgentService() }
        }

        layout.addView(title)
        layout.addView(statusText)
        layout.addView(permBtn)
        layout.addView(startBtn)
        setContentView(layout)

        refreshStatus()
        if (hasAllFilesAccess()) {
            startAgentService()
        }
    }

    override fun onResume() {
        super.onResume()
        if (hasAllFilesAccess() && !UsbFileService.isRunning) {
            startAgentService()
        }
        refreshStatus()
    }

    private fun hasAllFilesAccess(): Boolean {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Environment.isExternalStorageManager()
        } else {
            true
        }
    }

    private fun requestAllFilesAccess() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && !Environment.isExternalStorageManager()) {
            val intent = Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION).apply {
                data = Uri.parse("package:$packageName")
            }
            startActivity(intent)
        }
    }

    private fun startAgentService() {
        val intent = Intent(this, UsbFileService::class.java)
        ContextCompat.startForegroundService(this, intent)
        refreshStatus()
    }

    private fun refreshStatus() {
        val permOk = hasAllFilesAccess()
        statusText.text = buildString {
            appendLine("Socket: localabstract:fastfiles")
            appendLine("All Files Access: ${if (permOk) "Granted" else "Required"}")
            appendLine("Service Running: ${UsbFileService.isRunning}")
        }
    }
}
