// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import android.content.Context
import android.os.Process
import androidx.test.platform.app.InstrumentationRegistry
import com.brave.bravebot.core.Language
import com.brave.bravebot.session.replayHost
import java.io.File
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeoutOrNull
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.bravebot_session_bindings.Backoff
import uniffi.bravebot_session_bindings.ChatPresenter
import uniffi.bravebot_session_bindings.ClientSettings
import uniffi.bravebot_session_bindings.LinkEvent
import uniffi.bravebot_session_bindings.LinkListener
import uniffi.bravebot_session_bindings.QueuedTask
import uniffi.bravebot_session_bindings.ReadQueue

private const val FSI = "\u2068"
private const val PDI = "\u2069"

private class OneThreadQueue : ReadQueue {
    private val executor = Executors.newSingleThreadExecutor()

    override fun post(task: QueuedTask) {
        try {
            executor.execute { task.run() }
        } catch (_: RejectedExecutionException) {
        }
    }

    fun shutdown() = executor.shutdown()

    /** Stops taking tasks and waits for the ones queued, so nothing logs after this returns. */
    fun drain() {
        executor.shutdown()
        check(executor.awaitTermination(10, java.util.concurrent.TimeUnit.SECONDS)) { "the queue did not finish" }
    }
}

private class Quiet : LinkListener {
    override fun onEvent(event: LinkEvent) = Unit

    override fun onDiagnostic(message: String) = Unit
}

/** Every piece of content a screen draws, from between the isolates that set it apart. */
private fun contentOf(state: ChatState): Set<String> {
    val prompts = state.card?.prompts.orEmpty().flatMap { prompt ->
        listOfNotNull(prompt.header, prompt.question, prompt.place) +
            prompt.choices.flatMap { listOfNotNull(it.label, it.detail) }
    }.map { Line(Style.Body, it) }
    val lines = state.rows.flatMap { it.lines } + state.card?.lines.orEmpty() + prompts
    return lines.flatMap { Regex("$FSI(.*?)$PDI", RegexOption.DOT_MATCHES_ALL).findAll(it.runs.plain()).map { m -> m.groupValues[1] } }
        .map { it.trim() }
        .filter { it.length >= 5 }
        .toSet()
}

/** The files the app keeps, and its own log: the places a transcript must not be found. */
private fun traces(context: Context): List<Pair<String, ByteArray>> {
    val roots = listOfNotNull(context.dataDir, context.externalCacheDir?.parentFile)
    val files = roots.flatMap { it.walkTopDown().filter(File::isFile).toList() }
        .map { it.path to it.readBytes() }
    val log = Runtime.getRuntime().exec(arrayOf("logcat", "-d", "--pid=${Process.myPid()}"))
    val logged = log.inputStream.readBytes()
    log.waitFor()
    return files + ("logcat" to logged)
}

/** `text` as a JSON string writes it, so content saved as JSON is found too. */
private fun jsonEscaped(text: String): String = buildString {
    for (c in text) {
        when {
            c == '"' -> append("\\\"")
            c == '\\' -> append("\\\\")
            c == '\n' -> append("\\n")
            c.code < 0x20 || c.code > 0x7e -> append("\\u%04x".format(c.code))
            else -> append(c)
        }
    }
}

/** The needles found in `where`, in the text encodings a program writes and as JSON writes them. */
private fun found(needles: Set<String>, where: List<Pair<String, ByteArray>>): List<String> =
    where.flatMap { (name, bytes) ->
        val haystack = String(bytes, Charsets.ISO_8859_1)
        needles.filter { needle ->
            val spellings = listOf(needle, jsonEscaped(needle))
            spellings.any { spelling ->
                listOf(Charsets.UTF_8, Charsets.UTF_16LE, Charsets.UTF_16BE).any { charset ->
                    haystack.contains(String(spelling.toByteArray(charset), Charsets.ISO_8859_1))
                }
            }
        }.map { "$name: $it" }
    }

/** Plants a line in the log and waits until the log holds it, so a scan after it sees what was logged before it. */
private fun waitForLogToHold(marker: String) {
    android.util.Log.i("NoTraceOnDiskTest", marker)
    val deadline = System.nanoTime() + 10_000_000_000L
    while (System.nanoTime() < deadline) {
        val log = Runtime.getRuntime().exec(arrayOf("logcat", "-d", "--pid=${Process.myPid()}"))
        val text = String(log.inputStream.readBytes(), Charsets.UTF_8)
        log.waitFor()
        if (marker in text) return
        Thread.sleep(100)
    }
    throw AssertionError("the log did not hold the marker $marker within 10 s")
}

class NoTraceOnDiskTest {
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext

    /**
     * What the presenter and the chat model hold of a played session is kept in memory: no file of
     * the process and none of its log holds a row while the session runs and when it stops. The activity and the
     * debug app's session wiring are not run here, so what they write is not covered.
     */
    @Test
    fun aPlayedSessionLeavesNoRowContentInTheAppsFilesOrLog() = runBlocking {
        val queue = OneThreadQueue()
        val model = ChatModel(BindingsSaid(Language { "en-US" }))
        val host = replayHost(queue, Quiet(), ClientSettings(emptyList(), null, null), Backoff(1000u, 30000u, 60000u))
        val link = host.link()
        link.foreground()
        val presenter = ChatPresenter(
            link,
            link.connection()!!.attach("s1"),
            listOf("confirm", "run", "fetch", "ask"),
            "recording",
            null,
            true,
            model,
        )
        try {
            var seen = emptySet<String>()
            for (question in 1..4) {
                assertTrue("the recording played question $question", host.advance())
                val asked = awaitState("question $question, offering its answers", model) {
                    it.card?.answers?.offered == true && it.card.request == question.toULong()
                }
                seen += contentOf(asked)
                val request = asked.card!!.request!!
                if (asked.card.answers.how == Answer.Questions) {
                    presenter.choose(request, 0uL, 1uL)
                    awaitState("an answer to the questions", model) { it.card?.answers?.yesEnabled == true }
                    presenter.sendAnswers(request)
                } else {
                    presenter.readToEnd(request)
                    awaitState("a card whose yes is open", model) { it.card?.answers?.yesEnabled == true }
                    presenter.decide(request, true)
                }
            }
            assertTrue("the recording played its reply", host.advance())
            val done = awaitState("the reply, with no card", model) { it.card == null && it.rows.size >= 7 }
            seen += contentOf(done)
            presenter.stop()
            queue.drain()
            waitForLogToHold("end of the played session 7d41")
            assertTrue("the session showed content to look for: $seen", seen.size >= 3)
            assertEquals("the app kept what it showed", emptyList<String>(), found(seen, traces(context)))
        } finally {
            presenter.stop()
            queue.shutdown()
        }
    }

    /** The scan has to find what is there, or finding nothing says nothing. */
    @Test
    fun theScanFindsContentWrittenToAFileOrTheLog() {
        val canary = File(context.cacheDir, "canary.bin")
        val saved = File(context.filesDir, "canary.json")
        try {
            saved.writeText("""{"text":"canary \"quoted\" row \u00e9"}""")
            assertEquals(
                listOf("${saved.path}: canary \"quoted\" row é"),
                found(setOf("canary \"quoted\" row é"), traces(context)).filter { "canary.json" in it },
            )
            canary.writeText("before canary row 2f9c7 after")
            assertEquals(
                listOf("${canary.path}: canary row 2f9c7"),
                found(setOf("canary row 2f9c7"), traces(context)).filter { "canary.bin" in it },
            )
            android.util.Log.i("NoTraceOnDiskTest", "planted: a log line with canary row 2f9c7 in it")
            // The log keeps a line a moment after it is written, so look until it is there.
            val deadline = System.nanoTime() + 10_000_000_000L
            var inLog = emptyList<String>()
            while (inLog.isEmpty() && System.nanoTime() < deadline) {
                inLog = found(setOf("canary row 2f9c7"), traces(context)).filter { it.startsWith("logcat") }.distinct()
                if (inLog.isEmpty()) Thread.sleep(100)
            }
            assertEquals(listOf("logcat: canary row 2f9c7"), inLog)
        } finally {
            canary.delete()
            saved.delete()
        }
    }

    private suspend fun awaitState(what: String, model: ChatModel, ready: (ChatState) -> Boolean): ChatState {
        withTimeoutOrNull(10_000) {
            while (!ready(model.state.value)) delay(50)
        } ?: throw AssertionError("the screen did not reach: $what, within 10 s")
        return model.state.value
    }
}
