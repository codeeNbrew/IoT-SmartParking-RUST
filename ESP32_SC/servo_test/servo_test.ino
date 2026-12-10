#include <ESP32Servo.h>

const uint8_t PIN_SERVO = 25;

Servo servo;

void setup() {
  Serial.begin(115200);
  servo.setPeriodHertz(50);
  servo.attach(PIN_SERVO, 500, 2400);
}

void loop() {
  Serial.println("0 derajat");
  servo.write(0);
  delay(2000);
  Serial.println("90 derajat");
  servo.write(90);
  delay(2000);
}
