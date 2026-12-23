// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

import java.nio.BufferUnderflowException
import java.nio.ByteBuffer
import java.nio.charset.StandardCharsets

/** What a paired phone keeps: where the host is, the hash its key must have, and the phone's key. */
class PairingRecord(val address: String, val pin: ByteArray, val label: String?, val keyAlias: String) {
    override fun equals(other: Any?) =
        other is PairingRecord && address == other.address && pin.contentEquals(other.pin) &&
            label == other.label && keyAlias == other.keyAlias

    override fun hashCode() = listOf(address, pin.contentHashCode(), label, keyAlias).hashCode()
}

/** A send the core keeps until the host answers it. */
data class PendingSend(val messageId: String, val text: String, val instance: String, val session: String)

/** A record the storage holds is not one this version wrote. */
class CorruptRecord(message: String) : Exception(message)

/**
 * The bytes of the records the phone keeps. Each starts with a version, and a record that is
 * cut short, of another version or followed by more bytes is refused, not read as far as it goes.
 */
object RecordCodec {
    private const val VERSION: Byte = 1

    fun encode(record: PairingRecord): ByteArray = Writer().run {
        text(record.address)
        bytes(record.pin)
        optionalText(record.label)
        text(record.keyAlias)
        finish()
    }

    fun decodePairing(bytes: ByteArray): PairingRecord = Reader(bytes).run {
        val record = PairingRecord(text(), bytes(), optionalText(), text())
        end()
        record
    }

    fun encodeText(text: String): ByteArray = Writer().run {
        text(text)
        finish()
    }

    fun decodeText(bytes: ByteArray): String = Reader(bytes).run {
        val text = text()
        end()
        text
    }

    fun encode(sends: List<PendingSend>): ByteArray = Writer().run {
        count(sends.size)
        for (send in sends) {
            text(send.messageId)
            text(send.text)
            text(send.instance)
            text(send.session)
        }
        finish()
    }

    fun decodeSends(bytes: ByteArray): List<PendingSend> = Reader(bytes).run {
        val sends = List(count()) { PendingSend(text(), text(), text(), text()) }
        end()
        sends
    }

    private class Writer {
        private var out = ByteArray(0)

        init {
            out = byteArrayOf(VERSION)
        }

        fun count(value: Int) = int(value)

        fun bytes(value: ByteArray) {
            int(value.size)
            out += value
        }

        fun text(value: String) = bytes(value.toByteArray(StandardCharsets.UTF_8))

        fun optionalText(value: String?) {
            out += byteArrayOf(if (value == null) 0 else 1)
            if (value != null) text(value)
        }

        fun finish() = out

        private fun int(value: Int) {
            out += ByteBuffer.allocate(4).putInt(value).array()
        }
    }

    private class Reader(source: ByteArray) {
        private val buffer = ByteBuffer.wrap(source)

        init {
            if (source.isEmpty() || buffer.get() != VERSION) throw CorruptRecord("the record is of another version")
        }

        /** A count of records, which cannot be more than the bytes left, since each takes at least one. */
        fun count(): Int = int().also {
            if (it < 0 || it > buffer.remaining()) throw CorruptRecord("the record is cut short")
        }

        fun bytes(): ByteArray = guarded {
            val size = int()
            if (size < 0 || size > buffer.remaining()) throw CorruptRecord("the record is cut short")
            ByteArray(size).also { buffer.get(it) }
        }

        fun text(): String = String(bytes(), StandardCharsets.UTF_8)

        fun optionalText(): String? = when (guarded { buffer.get() }.toInt()) {
            0 -> null
            1 -> text()
            else -> throw CorruptRecord("the record has a flag that is neither 0 nor 1")
        }

        fun end() {
            if (buffer.hasRemaining()) throw CorruptRecord("the record has bytes after its end")
        }

        private fun int(): Int = guarded { buffer.getInt() }

        private fun <T> guarded(read: () -> T): T = try {
            read()
        } catch (_: BufferUnderflowException) {
            throw CorruptRecord("the record is cut short")
        }
    }
}
