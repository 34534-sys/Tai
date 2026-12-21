x <- (0:1999999) %% 1000L
data <- data.frame(price=x,units=x)
start <- proc.time()[["elapsed"]]
data$amount <- data$price * data$units
data$net <- data$amount + 7L
data$rate <- data$net / 2
output <- data[data$price >= 500L,]
cat((proc.time()[["elapsed"]] - start)*1000,"\n")
cat(nrow(output),sum(output$net),sum(output$rate),"\n")
